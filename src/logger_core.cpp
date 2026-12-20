#include "logger_core.h"

#include <algorithm>
#include <cwchar>
#include <cwctype>
#include <limits>
#include <regex>
#include <sstream>
#include <utility>

namespace seriallog {
namespace {

constexpr wchar_t kHexDigits[] = L"0123456789ABCDEF";

std::wstring PadNumber(unsigned value, int width)
{
    wchar_t buffer[32]{};
    std::swprintf(buffer, 32, L"%0*u", width, value);
    return buffer;
}

std::wstring TrimWhitespace(const std::wstring& text)
{
    size_t first = 0;
    while (first < text.size() && std::iswspace(text[first])) {
        ++first;
    }
    size_t last = text.size();
    while (last > first && std::iswspace(text[last - 1])) {
        --last;
    }
    return text.substr(first, last - first);
}

std::wstring Lowercase(const std::wstring& text)
{
    std::wstring result;
    result.reserve(text.size());
    for (wchar_t character : text) {
        result.push_back(static_cast<wchar_t>(std::towlower(character)));
    }
    return result;
}

}  // namespace

std::wstring LocalTime::Timestamp() const
{
    return PadNumber(value.wYear, 4) + L"-" + PadNumber(value.wMonth, 2) + L"-" +
           PadNumber(value.wDay, 2) + L" " + PadNumber(value.wHour, 2) + L":" +
           PadNumber(value.wMinute, 2) + L":" + PadNumber(value.wSecond, 2) +
           L"." + PadNumber(value.wMilliseconds, 3);
}

std::wstring LocalTime::Iso8601() const
{
    return PadNumber(value.wYear, 4) + L"-" + PadNumber(value.wMonth, 2) + L"-" +
           PadNumber(value.wDay, 2) + L"T" + PadNumber(value.wHour, 2) + L":" +
           PadNumber(value.wMinute, 2) + L":" + PadNumber(value.wSecond, 2) +
           L"." + PadNumber(value.wMilliseconds, 3) +
           FormatUtcOffset(offsetMinutes);
}

std::wstring LocalTime::CompactFileStamp() const
{
    return PadNumber(value.wYear, 4) + PadNumber(value.wMonth, 2) +
           PadNumber(value.wDay, 2) + L"_" + PadNumber(value.wHour, 2) +
           PadNumber(value.wMinute, 2) + PadNumber(value.wSecond, 2) + L"_" +
           PadNumber(value.wMilliseconds, 3);
}

LocalTime NowLocal()
{
    LocalTime result;
    GetLocalTime(&result.value);

    TIME_ZONE_INFORMATION zone{};
    const DWORD zoneId = GetTimeZoneInformation(&zone);
    LONG bias = zone.Bias;
    if (zoneId == TIME_ZONE_ID_DAYLIGHT) {
        bias += zone.DaylightBias;
    } else if (zoneId == TIME_ZONE_ID_STANDARD) {
        bias += zone.StandardBias;
    }
    result.offsetMinutes = -static_cast<int>(bias);
    return result;
}

std::wstring FormatUtcOffset(int offsetMinutes)
{
    const wchar_t sign = offsetMinutes >= 0 ? L'+' : L'-';
    const int absolute = offsetMinutes >= 0 ? offsetMinutes : -offsetMinutes;
    const int hours = absolute / 60;
    const int minutes = absolute % 60;
    wchar_t buffer[16]{};
    std::swprintf(buffer, 16, L"%c%02d:%02d", sign, hours, minutes);
    return buffer;
}

std::wstring FormatSystemError(DWORD error)
{
    LPWSTR messageBuffer = nullptr;
    const DWORD length = FormatMessageW(
        FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_FROM_SYSTEM |
            FORMAT_MESSAGE_IGNORE_INSERTS,
        nullptr, error, MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT),
        reinterpret_cast<LPWSTR>(&messageBuffer), 0, nullptr);

    std::wstring message;
    if (length != 0 && messageBuffer != nullptr) {
        message.assign(messageBuffer, length);
        LocalFree(messageBuffer);
    }

    while (!message.empty() &&
           (message.back() == L'\r' || message.back() == L'\n' ||
            message.back() == L' ' || message.back() == L'\t')) {
        message.pop_back();
    }

    const std::wstring code =
        L"错误 " + std::to_wstring(static_cast<unsigned long>(error));
    if (message.empty()) {
        return code;
    }
    return message + L"（" + code + L"）";
}

std::wstring DecodeBytes(const std::string& bytes, TextEncoding encoding)
{
    if (bytes.empty()) {
        return {};
    }

    const UINT codePage =
        encoding == TextEncoding::Utf8 ? CP_UTF8 : 54936;  // GB18030
    const int required = MultiByteToWideChar(
        codePage, 0, bytes.data(), static_cast<int>(bytes.size()), nullptr, 0);
    if (required <= 0) {
        return {};
    }

    std::wstring result(static_cast<size_t>(required), L'\0');
    MultiByteToWideChar(codePage, 0, bytes.data(),
                        static_cast<int>(bytes.size()), result.data(), required);
    return result;
}

std::wstring SanitizeText(const std::wstring& text)
{
    std::wstring result;
    result.reserve(text.size());

    for (size_t index = 0; index < text.size(); ++index) {
        const wchar_t character = text[index];

        if (character == 0xFEFF) {
            continue;
        }

        if (character == 0x1B) {
            if (index + 1 < text.size() && text[index + 1] == L'[') {
                index += 2;
                while (index < text.size() &&
                       !(text[index] >= 0x40 && text[index] <= 0x7E)) {
                    ++index;
                }
                continue;
            }
            if (index + 1 < text.size() && text[index + 1] == L']') {
                index += 2;
                while (index < text.size()) {
                    if (text[index] == 0x07) {
                        break;
                    }
                    if (text[index] == 0x1B && index + 1 < text.size() &&
                        text[index + 1] == L'\\') {
                        ++index;
                        break;
                    }
                    ++index;
                }
                continue;
            }
            continue;
        }

        if (character == L'\t') {
            result.push_back(character);
            continue;
        }

        if (character < 0x20 || character == 0x7F) {
            wchar_t escaped[8]{};
            std::swprintf(escaped, 8, L"\\x%02X",
                          static_cast<unsigned>(character));
            result += escaped;
            continue;
        }

        if (character >= 0x80 && character <= 0x9F) {
            wchar_t escaped[12]{};
            std::swprintf(escaped, 12, L"\\u%04X",
                          static_cast<unsigned>(character));
            result += escaped;
            continue;
        }

        result.push_back(character);
    }

    return result;
}

std::wstring MakeTimestampedLine(const std::wstring& timestamp,
                                 const std::wstring& message)
{
    return L"[" + timestamp + L"] " + message + L"\r\n";
}

std::wstring MakeHexLine(const std::wstring& timestamp,
                         uint64_t offset,
                         const uint8_t* data,
                         size_t size)
{
    wchar_t offsetText[32]{};
    std::swprintf(offsetText, 32, L"%08llX",
                  static_cast<unsigned long long>(offset));

    std::wstring result = L"[" + timestamp + L"] " + offsetText + L"  ";
    for (size_t index = 0; index < 16; ++index) {
        if (index < size) {
            const uint8_t value = data[index];
            result.push_back(kHexDigits[(value >> 4) & 0x0F]);
            result.push_back(kHexDigits[value & 0x0F]);
        } else {
            result += L"  ";
        }
        if (index != 15) {
            result.push_back(L' ');
        }
    }

    result += L"  |";
    for (size_t index = 0; index < size; ++index) {
        const uint8_t value = data[index];
        result.push_back(value >= 0x20 && value <= 0x7E
                             ? static_cast<wchar_t>(value)
                             : L'.');
    }
    result += L"|\r\n";
    return result;
}

std::string WideToUtf8(const std::wstring& text)
{
    if (text.empty()) {
        return {};
    }
    const int required =
        WideCharToMultiByte(CP_UTF8, 0, text.data(),
                            static_cast<int>(text.size()), nullptr, 0, nullptr,
                            nullptr);
    if (required <= 0) {
        return {};
    }
    std::string result(static_cast<size_t>(required), '\0');
    WideCharToMultiByte(CP_UTF8, 0, text.data(), static_cast<int>(text.size()),
                        result.data(), required, nullptr, nullptr);
    return result;
}

std::wstring Utf8ToWide(const std::string& text)
{
    if (text.empty()) {
        return {};
    }
    const int required =
        MultiByteToWideChar(CP_UTF8, 0, text.data(),
                            static_cast<int>(text.size()), nullptr, 0);
    if (required <= 0) {
        return {};
    }
    std::wstring result(static_cast<size_t>(required), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()),
                        result.data(), required);
    return result;
}

std::string EncodeText(const std::wstring& text, TextEncoding encoding)
{
    if (text.empty()) {
        return {};
    }
    if (encoding == TextEncoding::Utf8) {
        return WideToUtf8(text);
    }

    const int required =
        WideCharToMultiByte(54936, 0, text.data(),
                            static_cast<int>(text.size()), nullptr, 0,
                            nullptr, nullptr);
    if (required <= 0) {
        return {};
    }
    std::string result(static_cast<size_t>(required), '\0');
    WideCharToMultiByte(54936, 0, text.data(),
                        static_cast<int>(text.size()), result.data(),
                        required, nullptr, nullptr);
    return result;
}

bool ParseHexBytes(const std::wstring& text,
                   std::vector<uint8_t>& bytes,
                   std::wstring& error)
{
    bytes.clear();
    error.clear();

    auto hexValue = [](wchar_t character) -> int {
        if (character >= L'0' && character <= L'9') {
            return character - L'0';
        }
        if (character >= L'a' && character <= L'f') {
            return 10 + character - L'a';
        }
        if (character >= L'A' && character <= L'F') {
            return 10 + character - L'A';
        }
        return -1;
    };

    int highNibble = -1;
    for (size_t index = 0; index < text.size(); ++index) {
        const wchar_t character = text[index];
        const bool separator =
            std::iswspace(character) || character == L',' ||
            character == L';' || character == L':' ||
            character == L'-' || character == L'_';
        if (separator) {
            if (highNibble >= 0) {
                error =
                    L"HEX 数据必须由完整字节组成（每字节两位十六进制）。";
                return false;
            }
            continue;
        }

        if (character == L'0' && index + 1 < text.size() &&
            (text[index + 1] == L'x' || text[index + 1] == L'X')) {
            if (highNibble >= 0) {
                error =
                    L"HEX 数据必须由完整字节组成（每字节两位十六进制）。";
                return false;
            }
            ++index;
            continue;
        }

        const int value = hexValue(character);
        if (value < 0) {
            error = L"HEX 数据包含非法字符“" +
                    std::wstring(1, character) + L"”（位置 " +
                    std::to_wstring(index + 1) + L"）。";
            return false;
        }

        if (highNibble < 0) {
            highNibble = value;
        } else {
            bytes.push_back(
                static_cast<uint8_t>((highNibble << 4) | value));
            highNibble = -1;
        }
    }

    if (highNibble >= 0) {
        error = L"HEX 数据必须由完整字节组成（每字节两位十六进制）。";
        return false;
    }
    return true;
}

bool BuildSendPayload(const std::wstring& input,
                      TextEncoding encoding,
                      bool hexMode,
                      SendNewline newline,
                      std::string& payload,
                      std::wstring& error)
{
    payload.clear();
    error.clear();

    std::vector<uint8_t> bytes;
    if (hexMode) {
        if (!ParseHexBytes(input, bytes, error)) {
            return false;
        }
    } else {
        const std::string encoded = EncodeText(input, encoding);
        bytes.assign(encoded.begin(), encoded.end());
    }

    switch (newline) {
    case SendNewline::CrLf:
        bytes.push_back(0x0D);
        bytes.push_back(0x0A);
        break;
    case SendNewline::Lf:
        bytes.push_back(0x0A);
        break;
    case SendNewline::Cr:
        bytes.push_back(0x0D);
        break;
    case SendNewline::None:
    default:
        break;
    }

    if (bytes.empty()) {
        error = L"发送内容为空。";
        return false;
    }

    payload.assign(reinterpret_cast<const char*>(bytes.data()),
                   bytes.size());
    return true;
}

std::wstring MakeLogBaseName(int comNumber, const LocalTime& time)
{
    return L"COM" + std::to_wstring(comNumber) + L"_" +
           time.CompactFileStamp();
}

std::wstring EncodingDisplayName(TextEncoding encoding)
{
    return encoding == TextEncoding::Utf8 ? L"UTF-8" : L"GB18030";
}

std::wstring DisplayModeDisplayName(DisplayMode mode)
{
    return mode == DisplayMode::Text ? L"Text" : L"Hex";
}

std::wstring BuildLogHeader(const std::wstring& startedIso,
                            const std::wstring& portLabel,
                            const std::wstring& serialSummary,
                            TextEncoding encoding,
                            DisplayMode mode,
                            int idleMs,
                            const std::wstring& rawFileName)
{
    std::wostringstream header;
    header << L"# SerialLog Studio " << kAppVersion << L"\r\n";
    header << L"# Started: " << startedIso << L"\r\n";
    header << L"# Port: " << portLabel << L"\r\n";
    header << L"# Serial: " << serialSummary << L" | Encoding: "
           << EncodingDisplayName(encoding) << L" | Mode: "
           << DisplayModeDisplayName(mode) << L"\r\n";
    if (!rawFileName.empty()) {
        header << L"# Raw capture: " << rawFileName << L"\r\n";
    } else {
        header << L"# Raw capture: disabled\r\n";
    }
    if (mode == DisplayMode::Text) {
        header << L"# Format: [YYYY-MM-DD HH:MM:SS.mmm] message\r\n";
        header << L"# Idle flush: " << idleMs
               << L" ms (lines without CR/LF)\r\n";
    } else {
        header << L"# Format: [YYYY-MM-DD HH:MM:SS.mmm] offset  hex bytes  "
                  L"|ASCII|\r\n";
        header << L"# Idle flush: " << idleMs
               << L" ms (trailing bytes shorter than 16)\r\n";
    }
    return header.str();
}

std::wstring BuildLogFooter(const std::wstring& endedIso,
                            uint64_t receivedBytes,
                            uint64_t entryCount)
{
    std::wostringstream footer;
    footer << L"# Ended: " << endedIso << L"\r\n";
    footer << L"# Received: " << receivedBytes << L" bytes | " << entryCount
           << L" log entries\r\n";
    return footer.str();
}

bool MessageFilter::Configure(FilterMode mode,
                              const std::wstring& pattern,
                              bool caseSensitive,
                              std::wstring& error)
{
    error.clear();

    if (pattern.empty()) {
        mode_ = mode;
        caseSensitive_ = caseSensitive;
        active_ = false;
        terms_.clear();
        return true;
    }

    if (mode == FilterMode::Regex) {
        auto flags = std::regex_constants::ECMAScript |
                     std::regex_constants::optimize;
        if (!caseSensitive) {
            flags |= std::regex_constants::icase;
        }
        try {
            std::wregex compiled(pattern, flags);
            regex_ = std::move(compiled);
        } catch (const std::regex_error&) {
            error = L"正则表达式语法错误";
            return false;
        }

        mode_ = mode;
        caseSensitive_ = caseSensitive;
        active_ = true;
        terms_.clear();
        return true;
    }

    std::vector<std::wstring> terms;
    size_t start = 0;
    while (start <= pattern.size()) {
        const size_t separator = pattern.find(L'|', start);
        const size_t end =
            separator == std::wstring::npos ? pattern.size() : separator;
        std::wstring term =
            TrimWhitespace(pattern.substr(start, end - start));
        if (!term.empty()) {
            terms.push_back(caseSensitive ? term : Lowercase(term));
        }
        if (separator == std::wstring::npos) {
            break;
        }
        start = separator + 1;
    }

    mode_ = mode;
    caseSensitive_ = caseSensitive;
    active_ = !terms.empty();
    terms_ = std::move(terms);
    return true;
}

bool MessageFilter::ShouldShow(const std::wstring& message) const
{
    if (!active_) {
        return true;
    }
    if (mode_ == FilterMode::Regex) {
        return std::regex_search(message, regex_);
    }

    const std::wstring haystack =
        caseSensitive_ ? message : Lowercase(message);
    bool found = false;
    for (const std::wstring& term : terms_) {
        if (haystack.find(term) != std::wstring::npos) {
            found = true;
            break;
        }
    }
    return mode_ == FilterMode::Include ? found : !found;
}

bool MessageFilter::active() const
{
    return active_;
}

LineAssembler::LineAssembler(size_t maxLineBytes)
    : maxLineBytes_(maxLineBytes == 0 ? 64 * 1024 : maxLineBytes)
{
}

void LineAssembler::Feed(const uint8_t* data,
                         size_t size,
                         const Callback& onLine)
{
    for (size_t index = 0; index < size; ++index) {
        const uint8_t value = data[index];
        if (value == '\r') {
            Emit(onLine);
            previousWasCarriageReturn_ = true;
        } else if (value == '\n') {
            if (previousWasCarriageReturn_) {
                previousWasCarriageReturn_ = false;
            } else {
                Emit(onLine);
            }
        } else {
            previousWasCarriageReturn_ = false;
            buffer_.push_back(static_cast<char>(value));
            if (buffer_.size() >= maxLineBytes_) {
                Emit(onLine);
            }
        }
    }
}

void LineAssembler::Flush(const Callback& onLine)
{
    Emit(onLine);
    previousWasCarriageReturn_ = false;
}

bool LineAssembler::HasPending() const
{
    return !buffer_.empty();
}

void LineAssembler::Emit(const Callback& onLine)
{
    if (!buffer_.empty()) {
        onLine(buffer_);
    }
    buffer_.clear();
}

void HexDumper::Feed(const uint8_t* data,
                     size_t size,
                     const Callback& onChunk)
{
    buffer_.insert(buffer_.end(), data, data + size);
    while (buffer_.size() >= 16) {
        onChunk(offset_, buffer_.data(), 16);
        offset_ += 16;
        buffer_.erase(buffer_.begin(), buffer_.begin() + 16);
    }
}

void HexDumper::Flush(const Callback& onChunk)
{
    if (!buffer_.empty()) {
        onChunk(offset_, buffer_.data(), buffer_.size());
        offset_ += buffer_.size();
        buffer_.clear();
    }
}

bool HexDumper::HasPending() const
{
    return !buffer_.empty();
}

}  // namespace seriallog
