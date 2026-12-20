#pragma once

#ifndef NOMINMAX
#define NOMINMAX
#endif

#include <windows.h>

#include <cstddef>
#include <cstdint>
#include <functional>
#include <regex>
#include <string>
#include <vector>

namespace seriallog {

constexpr wchar_t kAppVersion[] = L"1.0.0";

enum class TextEncoding {
    Utf8 = 0,
    Gb18030 = 1,
};

enum class DisplayMode {
    Text = 0,
    Hex = 1,
};

enum class FilterMode {
    Include = 0,
    Exclude = 1,
    Regex = 2,
};

enum class SendNewline {
    None = 0,
    CrLf = 1,
    Lf = 2,
    Cr = 3,
};

struct LocalTime {
    SYSTEMTIME value{};
    int offsetMinutes = 0;

    std::wstring Timestamp() const;
    std::wstring Iso8601() const;
    std::wstring CompactFileStamp() const;
};

LocalTime NowLocal();
std::wstring FormatUtcOffset(int offsetMinutes);
std::wstring FormatSystemError(DWORD error);

std::wstring DecodeBytes(const std::string& bytes, TextEncoding encoding);
std::wstring SanitizeText(const std::wstring& text);
std::wstring MakeTimestampedLine(const std::wstring& timestamp,
                                 const std::wstring& message);
std::wstring MakeHexLine(const std::wstring& timestamp,
                         uint64_t offset,
                         const uint8_t* data,
                         size_t size);

std::string WideToUtf8(const std::wstring& text);
std::wstring Utf8ToWide(const std::string& text);
std::string EncodeText(const std::wstring& text, TextEncoding encoding);
bool ParseHexBytes(const std::wstring& text,
                   std::vector<uint8_t>& bytes,
                   std::wstring& error);
bool BuildSendPayload(const std::wstring& input,
                      TextEncoding encoding,
                      bool hexMode,
                      SendNewline newline,
                      std::string& payload,
                      std::wstring& error);

std::wstring MakeLogBaseName(int comNumber, const LocalTime& time);
std::wstring EncodingDisplayName(TextEncoding encoding);
std::wstring DisplayModeDisplayName(DisplayMode mode);
std::wstring BuildLogHeader(const std::wstring& startedIso,
                            const std::wstring& portLabel,
                            const std::wstring& serialSummary,
                            TextEncoding encoding,
                            DisplayMode mode,
                            int idleMs,
                            const std::wstring& rawFileName);
std::wstring BuildLogFooter(const std::wstring& endedIso,
                            uint64_t receivedBytes,
                            uint64_t entryCount);

class MessageFilter {
public:
    bool Configure(FilterMode mode,
                   const std::wstring& pattern,
                   bool caseSensitive,
                   std::wstring& error);
    bool ShouldShow(const std::wstring& message) const;
    bool active() const;

private:
    FilterMode mode_ = FilterMode::Include;
    bool caseSensitive_ = false;
    bool active_ = false;
    std::vector<std::wstring> terms_;
    std::wregex regex_;
};

class LineAssembler {
public:
    using Callback = std::function<void(const std::string&)>;

    explicit LineAssembler(size_t maxLineBytes = 64 * 1024);

    void Feed(const uint8_t* data, size_t size, const Callback& onLine);
    void Flush(const Callback& onLine);
    bool HasPending() const;

private:
    void Emit(const Callback& onLine);

    std::string buffer_;
    size_t maxLineBytes_ = 64 * 1024;
    bool previousWasCarriageReturn_ = false;
};

class HexDumper {
public:
    using Callback =
        std::function<void(uint64_t offset, const uint8_t* data, size_t size)>;

    void Feed(const uint8_t* data, size_t size, const Callback& onChunk);
    void Flush(const Callback& onChunk);
    bool HasPending() const;

private:
    std::vector<uint8_t> buffer_;
    uint64_t offset_ = 0;
};

}  // namespace seriallog
