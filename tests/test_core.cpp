#include "../src/logger_core.h"

#include <cstdint>
#include <iostream>
#include <string>
#include <vector>

namespace {

int failures = 0;

void Check(bool condition, const char* expression, int line)
{
    if (!condition) {
        std::cerr << "FAIL line " << line << ": " << expression << "\n";
        ++failures;
    }
}

#define CHECK(expression) Check((expression), #expression, __LINE__)

std::string Bytes(std::initializer_list<int> values)
{
    std::string result;
    for (int value : values) {
        result.push_back(static_cast<char>(value));
    }
    return result;
}

void TestLineAssembler()
{
    seriallog::LineAssembler assembler;
    std::vector<std::string> lines;
    auto collect = [&](const std::string& line) { lines.push_back(line); };

    const std::string first = "alpha\r";
    const std::string second = "\nbeta\ngamma\r\npartial";
    assembler.Feed(reinterpret_cast<const uint8_t*>(first.data()),
                   first.size(), collect);
    assembler.Feed(reinterpret_cast<const uint8_t*>(second.data()),
                   second.size(), collect);
    CHECK(assembler.HasPending());
    assembler.Flush(collect);
    CHECK(!assembler.HasPending());

    const std::vector<std::string> expected = {
        "alpha", "beta", "gamma", "partial"};
    CHECK(lines == expected);

    lines.clear();
    const std::string mixed = "\r\n\r\none\rtwo\r\nthree\n";
    assembler.Feed(reinterpret_cast<const uint8_t*>(mixed.data()),
                   mixed.size(), collect);
    assembler.Flush(collect);
    const std::vector<std::string> expectedMixed = {
        "one", "two", "three"};
    CHECK(lines == expectedMixed);

    lines.clear();
    seriallog::LineAssembler bounded(4);
    const std::string continuous = "abcdefghij";
    bounded.Feed(reinterpret_cast<const uint8_t*>(continuous.data()),
                 continuous.size(), collect);
    bounded.Flush(collect);
    const std::vector<std::string> expectedBounded = {"abcd", "efgh",
                                                      "ij"};
    CHECK(lines == expectedBounded);
}

void TestDecodeAndSanitize()
{
    const std::string utf8 = Bytes({0xE4, 0xB8, 0xAD, 0xE6, 0x96, 0x87});
    CHECK(seriallog::DecodeBytes(utf8, seriallog::TextEncoding::Utf8) ==
          L"中文");

    const std::string gbk = Bytes({0xD6, 0xD0, 0xCE, 0xC4});
    CHECK(seriallog::DecodeBytes(gbk, seriallog::TextEncoding::Gb18030) ==
          L"中文");

    const std::wstring dirty =
        L"\xFEFF\x1B[31mError\x1B[0m\t\x01\x7F\x1B]0;title\x07!";
    CHECK(seriallog::SanitizeText(dirty) == L"Error\t\\x01\\x7F!");
    CHECK(seriallog::SanitizeText(L"A\x1B[2JB") == L"AB");
}

void TestHexDumper()
{
    std::vector<uint8_t> bytes(20);
    for (size_t index = 0; index < bytes.size(); ++index) {
        bytes[index] = static_cast<uint8_t>(index);
    }

    seriallog::HexDumper dumper;
    std::vector<size_t> sizes;
    std::vector<uint64_t> offsets;
    auto collect = [&](uint64_t offset, const uint8_t*, size_t size) {
        offsets.push_back(offset);
        sizes.push_back(size);
    };
    dumper.Feed(bytes.data(), bytes.size(), collect);
    CHECK(dumper.HasPending());
    dumper.Flush(collect);
    CHECK(!dumper.HasPending());

    const std::vector<size_t> expectedSizes = {16, 4};
    const std::vector<uint64_t> expectedOffsets = {0, 16};
    CHECK(sizes == expectedSizes);
    CHECK(offsets == expectedOffsets);

    const uint8_t sample[] = {0x41, 0x00, 0x7F, 0xFF};
    const std::wstring line =
        seriallog::MakeHexLine(L"T", 0x10, sample, 4);
    const std::wstring expected =
        L"[T] 00000010  41 00 7F FF" + std::wstring(38, L' ') +
        L"|A...|\r\n";
    CHECK(line == expected);
}

void TestFormatting()
{
    seriallog::LocalTime time;
    time.value.wYear = 2026;
    time.value.wMonth = 12;
    time.value.wDay = 19;
    time.value.wHour = 16;
    time.value.wMinute = 30;
    time.value.wSecond = 12;
    time.value.wMilliseconds = 345;
    time.offsetMinutes = 8 * 60;

    CHECK(time.Timestamp() == L"2026-12-19 16:30:12.345");
    CHECK(time.Iso8601() == L"2026-12-19T16:30:12.345+08:00");
    CHECK(time.CompactFileStamp() == L"20261219_163012_345");
    CHECK(seriallog::MakeLogBaseName(7, time) ==
          L"COM7_20261219_163012_345");
    CHECK(seriallog::FormatUtcOffset(-300) == L"-05:00");
    CHECK(seriallog::FormatUtcOffset(330) == L"+05:30");

    const std::wstring line =
        seriallog::MakeTimestampedLine(time.Timestamp(), L"boot ok");
    CHECK(line == L"[2026-12-19 16:30:12.345] boot ok\r\n");

    const std::wstring header = seriallog::BuildLogHeader(
        time.Iso8601(), L"COM7 — CH340", L"115200 8N1 | Flow: None",
        seriallog::TextEncoding::Utf8, seriallog::DisplayMode::Text, 300,
        L"COM7_20261219_163012_345.bin");
    CHECK(header.find(L"# Port: COM7 — CH340\r\n") != std::wstring::npos);
    CHECK(header.find(L"# Serial: 115200 8N1 | Flow: None | Encoding: UTF-8 | "
                      L"Mode: Text\r\n") != std::wstring::npos);
    CHECK(header.find(L"# Raw capture: COM7_20261219_163012_345.bin\r\n") !=
          std::wstring::npos);
    CHECK(header.find(L"# Idle flush: 300 ms") != std::wstring::npos);

    const std::wstring footer =
        seriallog::BuildLogFooter(time.Iso8601(), 1234, 56);
    CHECK(footer ==
          L"# Ended: 2026-12-19T16:30:12.345+08:00\r\n"
          L"# Received: 1234 bytes | 56 log entries\r\n");
}

void TestUtf8RoundTrip()
{
    const std::wstring text = L"串口日志 STM32 — 115200";
    CHECK(seriallog::Utf8ToWide(seriallog::WideToUtf8(text)) == text);
}

void TestMessageFilter()
{
    seriallog::MessageFilter filter;
    std::wstring error;

    CHECK(filter.Configure(seriallog::FilterMode::Include,
                           L"[SENSOR]|TEMP", false, error));
    CHECK(filter.active());
    CHECK(filter.ShouldShow(L"[sensor] temp=24.6"));
    CHECK(filter.ShouldShow(L"TEMP: 25"));
    CHECK(!filter.ShouldShow(L"[WIFI] rssi=-60"));

    CHECK(filter.Configure(seriallog::FilterMode::Exclude,
                           L"DEBUG|HEARTBEAT", false, error));
    CHECK(filter.active());
    CHECK(!filter.ShouldShow(L"debug: tick"));
    CHECK(!filter.ShouldShow(L"[heartbeat]"));
    CHECK(filter.ShouldShow(L"[SENSOR] temp=24.6"));

    CHECK(filter.Configure(seriallog::FilterMode::Regex,
                           L"^\\[(WARN|ERROR)\\]", true, error));
    CHECK(filter.active());
    CHECK(filter.ShouldShow(L"[WARN] low battery"));
    CHECK(!filter.ShouldShow(L"[warn] low battery"));
    CHECK(!filter.ShouldShow(L"info [WARN] inside"));

    CHECK(filter.Configure(seriallog::FilterMode::Regex,
                           L"^\\[(WARN|ERROR)\\]", false, error));
    CHECK(filter.ShouldShow(L"[warn] low battery"));
    CHECK(filter.Configure(seriallog::FilterMode::Regex, L"temp=\\d+",
                           false, error));
    CHECK(filter.ShouldShow(L"sensor temp=24.6"));
    CHECK(!filter.ShouldShow(L"sensor temp=unknown"));

    CHECK(!filter.Configure(seriallog::FilterMode::Regex, L"[", false,
                            error));
    CHECK(!error.empty());
    CHECK(filter.ShouldShow(L"sensor temp=24.6"));

    CHECK(filter.Configure(seriallog::FilterMode::Exclude, L"", false,
                           error));
    CHECK(!filter.active());
    CHECK(filter.ShouldShow(L"anything"));

    CHECK(filter.Configure(seriallog::FilterMode::Include, L"Sensor", true,
                           error));
    CHECK(filter.ShouldShow(L"[Sensor] ok"));
    CHECK(!filter.ShouldShow(L"[sensor] ok"));
    CHECK(filter.Configure(seriallog::FilterMode::Include, L" | ", false,
                           error));
    CHECK(!filter.active());
    CHECK(filter.ShouldShow(L"anything"));
}

void TestSendPayload()
{
    std::vector<uint8_t> bytes;
    std::wstring error;

    CHECK(seriallog::ParseHexBytes(L"AA bb, 0x0C\nFF", bytes, error));
    const std::vector<uint8_t> expectedHex = {0xAA, 0xBB, 0x0C, 0xFF};
    CHECK(bytes == expectedHex);
    CHECK(!seriallog::ParseHexBytes(L"AA GG", bytes, error));
    CHECK(!error.empty());
    CHECK(!seriallog::ParseHexBytes(L"A", bytes, error));
    CHECK(!error.empty());

    std::string payload;
    CHECK(seriallog::BuildSendPayload(
        L"AT", seriallog::TextEncoding::Utf8, false,
        seriallog::SendNewline::CrLf, payload, error));
    CHECK(payload == "AT\r\n");
    CHECK(seriallog::BuildSendPayload(
        L"AT", seriallog::TextEncoding::Utf8, false,
        seriallog::SendNewline::None, payload, error));
    CHECK(payload == "AT");
    CHECK(seriallog::BuildSendPayload(
        L"", seriallog::TextEncoding::Utf8, false,
        seriallog::SendNewline::Lf, payload, error));
    CHECK(payload == "\n");
    CHECK(!seriallog::BuildSendPayload(
        L"", seriallog::TextEncoding::Utf8, false,
        seriallog::SendNewline::None, payload, error));
    CHECK(!error.empty());

    CHECK(seriallog::BuildSendPayload(
        L"AA 55", seriallog::TextEncoding::Utf8, true,
        seriallog::SendNewline::Cr, payload, error));
    CHECK(payload == Bytes({0xAA, 0x55, 0x0D}));

    CHECK(seriallog::BuildSendPayload(
        L"中文", seriallog::TextEncoding::Gb18030, false,
        seriallog::SendNewline::None, payload, error));
    CHECK(payload == Bytes({0xD6, 0xD0, 0xCE, 0xC4}));
    CHECK(seriallog::BuildSendPayload(
        L"中文", seriallog::TextEncoding::Utf8, false,
        seriallog::SendNewline::None, payload, error));
    CHECK(payload == Bytes({0xE4, 0xB8, 0xAD, 0xE6, 0x96, 0x87}));
}

}  // namespace

int main()
{
    TestLineAssembler();
    TestDecodeAndSanitize();
    TestHexDumper();
    TestFormatting();
    TestUtf8RoundTrip();
    TestMessageFilter();
    TestSendPayload();

    if (failures != 0) {
        std::cerr << failures << " test(s) failed.\n";
        return 1;
    }
    std::cout << "All logger_core tests passed.\n";
    return 0;
}
