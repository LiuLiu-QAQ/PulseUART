#include "logger_core.h"
#include "../resources/resource.h"
#include "modern_ui.h"
#include "serial_port.h"

#include <windows.h>

#include <commctrl.h>
#include <dwmapi.h>
#include <shobjidl.h>
#include <shellapi.h>
#include <uxtheme.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cwchar>
#include <cwctype>
#include <deque>
#include <filesystem>
#include <memory>
#include <mutex>
#include <string>
#include <system_error>
#include <thread>
#include <vector>

namespace {

namespace fs = std::filesystem;
using seriallog::DisplayMode;
using seriallog::FilterMode;
using seriallog::LineAssembler;
using seriallog::HexDumper;
using seriallog::LocalTime;
using seriallog::MessageFilter;
using seriallog::SerialConfig;
using seriallog::SerialPortInfo;
using seriallog::SendNewline;
using seriallog::TextEncoding;

constexpr UINT kMsgData = WM_APP + 1;
constexpr UINT kMsgError = WM_APP + 2;
constexpr UINT kMsgOpened = WM_APP + 3;
constexpr UINT kMsgSent = WM_APP + 4;
constexpr UINT kMsgSendError = WM_APP + 5;
constexpr UINT_PTR kStatsTimer = 1;
constexpr UINT_PTR kFilterTimer = 2;
constexpr UINT_PTR kSendTimer = 3;
constexpr UINT_PTR kSendIntervalTimer = 4;
constexpr size_t kMaxHistoryCharacters = 2000000;
constexpr size_t kKeepHistoryCharacters = 1200000;
constexpr int kTitleHeight = 48;
constexpr int kNavHeight = 42;
constexpr int kStatusHeight = 30;
constexpr int kQuickChipCount = 6;

enum class Page : int {
    Receive = 0,
    Send = 1,
    Logs = 2,
    Settings = 3,
    About = 4,
    Count = 5,
};

enum ChromeAction : int {
    kActionNone = -1,
    kActionTheme = 1,
    kActionPin,
    kActionMinimize,
    kActionMaximize,
    kActionClose,
    kActionSearch,
    kActionTabBase = 100,
    kActionChipBase = 200,
};

enum ControlId : int {
    IDC_PORT_LABEL = 1000,
    IDC_PORT_COMBO,
    IDC_REFRESH,
    IDC_BAUD_LABEL,
    IDC_BAUD_COMBO,
    IDC_DATABITS_LABEL,
    IDC_DATABITS_COMBO,
    IDC_PARITY_LABEL,
    IDC_PARITY_COMBO,
    IDC_STOPBITS_LABEL,
    IDC_STOPBITS_COMBO,
    IDC_FLOW_LABEL,
    IDC_FLOW_COMBO,
    IDC_ENCODING_LABEL,
    IDC_ENCODING_COMBO,
    IDC_MODE_LABEL,
    IDC_MODE_COMBO,
    IDC_SAVE_RAW,
    IDC_AUTOSCROLL,
    IDC_IDLE_LABEL,
    IDC_IDLE_COMBO,
    IDC_DIR_LABEL,
    IDC_DIR_EDIT,
    IDC_BROWSE_DIR,
    IDC_DEFAULT_DIR,
    IDC_OPEN_DIR,
    IDC_OPEN_CLOSE,
    IDC_CLEAR,
    IDC_STATUS_LABEL,
    IDC_FILTER_LABEL,
    IDC_FILTER_MODE,
    IDC_FILTER_EDIT,
    IDC_FILTER_CASE,
    IDC_FILTER_CLEAR,
    IDC_FILTER_STATUS,
    IDC_SEND_LABEL,
    IDC_SEND_BUTTON,
    IDC_SEND_CLEAR,
    IDC_TIMED_SEND,
    IDC_SEND_INTERVAL_LABEL,
    IDC_SEND_INTERVAL,
    IDC_SEND_HEX,
    IDC_SEND_NEWLINE_LABEL,
    IDC_SEND_NEWLINE,
    IDC_SEND_STATUS,
    IDC_SEND_EDIT,
    IDC_LOG_EDIT,
    IDC_FOOTER_LABEL,
};

struct DisplayEntry {
    std::wstring message;
    std::wstring formatted;
};

struct UiBatch {
    std::vector<DisplayEntry> entries;
};

struct OpenResult {
    HANDLE port = INVALID_HANDLE_VALUE;
    std::wstring error;
};

struct SessionConfig {
    SerialConfig serial;
    TextEncoding encoding = TextEncoding::Utf8;
    DisplayMode mode = DisplayMode::Text;
    bool saveRaw = true;
    bool autoScroll = true;
    bool darkTheme = false;
    int idleMs = 300;
    std::wstring directory;
    std::wstring portLabel;
    std::wstring serialSummary;
};

struct PersistedSettings {
    int port = 0;
    int baud = 115200;
    int dataBits = 8;
    int parity = 0;
    int stopBits = 0;
    int flow = 0;
    int encoding = 0;
    int mode = 0;
    int idleIndex = 1;
    bool saveRaw = true;
    bool autoScroll = true;
    std::wstring exportDir;
    int filterMode = 0;
    bool filterCaseSensitive = false;
    std::wstring filterPattern;
    int sendNewline = 1;
    bool sendHex = false;
    int sendInterval = 1000;
};

std::wstring Trim(const std::wstring& text)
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

bool ParseInteger(const std::wstring& text, int& value)
{
    const std::wstring trimmed = Trim(text);
    if (trimmed.empty()) {
        return false;
    }

    wchar_t* end = nullptr;
    const long parsed = std::wcstol(trimmed.c_str(), &end, 10);
    if (end == trimmed.c_str() || *end != L'\0') {
        return false;
    }
    value = static_cast<int>(parsed);
    return true;
}

std::wstring ExecutablePath()
{
    std::wstring buffer(1024, L'\0');
    for (;;) {
        const DWORD length =
            GetModuleFileNameW(nullptr, buffer.data(),
                               static_cast<DWORD>(buffer.size()));
        if (length == 0) {
            return L".";
        }
        if (length < buffer.size()) {
            buffer.resize(length);
            return buffer;
        }
        buffer.resize(buffer.size() * 2);
    }
}

std::wstring ExecutableDirectory()
{
    const fs::path executable(ExecutablePath());
    const fs::path directory = executable.parent_path();
    return directory.empty() ? L"." : directory.wstring();
}

std::wstring DefaultExportDirectory()
{
    fs::path directory(ExecutableDirectory());
    directory /= L"log";
    return directory.wstring();
}

std::wstring SettingsFilePath()
{
    std::wstring localAppData(32768, L'\0');
    const DWORD length =
        GetEnvironmentVariableW(L"LOCALAPPDATA", localAppData.data(),
                                static_cast<DWORD>(localAppData.size()));
    std::wstring base =
        length > 0 && length < localAppData.size()
            ? std::wstring(localAppData.data(), length)
            : ExecutableDirectory();

    fs::path directory(base);
    directory /= L"SerialLogStudio";
    std::error_code error;
    fs::create_directories(directory, error);
    directory /= L"settings.ini";
    return directory.wstring();
}

int ReadIniInt(const wchar_t* key,
               int fallback,
               const std::wstring& path)
{
    return static_cast<int>(
        GetPrivateProfileIntW(L"settings", key, fallback, path.c_str()));
}

std::wstring ReadIniString(const wchar_t* key, const std::wstring& path)
{
    std::wstring buffer(4096, L'\0');
    const DWORD length = GetPrivateProfileStringW(
        L"settings", key, L"", buffer.data(),
        static_cast<DWORD>(buffer.size()), path.c_str());
    buffer.resize(length);
    return buffer;
}

void WriteIniValue(const wchar_t* key,
                   const std::wstring& value,
                   const std::wstring& path)
{
    WritePrivateProfileStringW(L"settings", key, value.c_str(), path.c_str());
}

std::wstring FormatByteCount(uint64_t bytes)
{
    wchar_t buffer[64]{};
    if (bytes < 1024) {
        std::swprintf(buffer, 64, L"%llu B",
                      static_cast<unsigned long long>(bytes));
    } else if (bytes < 1024ULL * 1024ULL) {
        std::swprintf(buffer, 64, L"%.1f KB", static_cast<double>(bytes) / 1024.0);
    } else if (bytes < 1024ULL * 1024ULL * 1024ULL) {
        std::swprintf(buffer, 64, L"%.2f MB",
                      static_cast<double>(bytes) / (1024.0 * 1024.0));
    } else {
        std::swprintf(buffer, 64, L"%.2f GB",
                      static_cast<double>(bytes) /
                          (1024.0 * 1024.0 * 1024.0));
    }
    return buffer;
}

bool WriteAllBytes(HANDLE file, const std::string& data, DWORD& errorCode)
{
    const char* cursor = data.data();
    size_t remaining = data.size();
    while (remaining > 0) {
        const DWORD chunk = static_cast<DWORD>(
            std::min<size_t>(remaining, 1024 * 1024));
        DWORD written = 0;
        if (!WriteFile(file, cursor, chunk, &written, nullptr) ||
            written == 0) {
            errorCode = GetLastError();
            return false;
        }
        cursor += written;
        remaining -= written;
    }
    return true;
}

void CollapseComboSelection(HWND combo)
{
    if (combo == nullptr) {
        return;
    }
    const int length = GetWindowTextLengthW(combo);
    SendMessageW(combo, CB_SETEDITSEL, 0, MAKELPARAM(length, length));
}

bool SystemPrefersDark()
{
    DWORD value = 1;
    DWORD size = sizeof(value);
    DWORD type = 0;
    HKEY key = nullptr;
    if (RegOpenKeyExW(
            HKEY_CURRENT_USER,
            L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
            0, KEY_READ, &key) == ERROR_SUCCESS) {
        const LONG result =
            RegQueryValueExW(key, L"AppsUseLightTheme", nullptr, &type,
                             reinterpret_cast<LPBYTE>(&value), &size);
        RegCloseKey(key);
        if (result == ERROR_SUCCESS && type == REG_DWORD) {
            return value == 0;
        }
    }
    return false;
}

ui::RectF ToRectF(const RECT& rect)
{
    return ui::RectF(static_cast<float>(rect.left),
                     static_cast<float>(rect.top),
                     static_cast<float>(rect.right - rect.left),
                     static_cast<float>(rect.bottom - rect.top));
}

bool CreateUniqueSessionFiles(const std::wstring& directory,
                              const std::wstring& baseName,
                              bool createRawFile,
                              HANDLE& logFile,
                              HANDLE& rawFile,
                              std::wstring& logPath,
                              std::wstring& rawPath,
                              std::wstring& error)
{
    logFile = INVALID_HANDLE_VALUE;
    rawFile = INVALID_HANDLE_VALUE;
    logPath.clear();
    rawPath.clear();

    std::error_code fsError;
    fs::create_directories(directory, fsError);
    if (!fs::is_directory(directory, fsError)) {
        error = L"无法创建或访问导出目录：\n" + directory +
                L"\n请检查路径和写入权限。";
        return false;
    }

    const fs::path directoryPath(directory);
    for (int suffix = 1; suffix <= 999; ++suffix) {
        std::wstring stem = baseName;
        if (suffix > 1) {
            stem += L"_" + std::to_wstring(suffix);
        }

        const fs::path candidateLog = directoryPath / (stem + L".log");
        const fs::path candidateRaw = directoryPath / (stem + L".bin");

        HANDLE logHandle = CreateFileW(
            candidateLog.c_str(), GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_DELETE, nullptr, CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_SEQUENTIAL_SCAN, nullptr);
        if (logHandle == INVALID_HANDLE_VALUE) {
            const DWORD openError = GetLastError();
            if (openError == ERROR_FILE_EXISTS ||
                openError == ERROR_ALREADY_EXISTS) {
                continue;
            }
            error = L"无法创建日志文件：\n" + candidateLog.wstring() + L"\n" +
                    seriallog::FormatSystemError(openError);
            return false;
        }

        HANDLE rawHandle = INVALID_HANDLE_VALUE;
        if (createRawFile) {
            rawHandle = CreateFileW(
                candidateRaw.c_str(), GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_DELETE, nullptr, CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_SEQUENTIAL_SCAN, nullptr);
            if (rawHandle == INVALID_HANDLE_VALUE) {
                const DWORD rawError = GetLastError();
                CloseHandle(logHandle);
                DeleteFileW(candidateLog.c_str());
                if (rawError == ERROR_FILE_EXISTS ||
                    rawError == ERROR_ALREADY_EXISTS) {
                    continue;
                }
                error = L"无法创建原始数据文件：\n" + candidateRaw.wstring() +
                        L"\n" + seriallog::FormatSystemError(rawError);
                return false;
            }
        }

        logFile = logHandle;
        rawFile = rawHandle;
        logPath = candidateLog.wstring();
        rawPath = createRawFile ? candidateRaw.wstring() : std::wstring();
        return true;
    }

    error = L"导出目录中同名日志过多，无法生成唯一文件名。";
    return false;
}

bool PickFolder(HWND owner,
                const std::wstring& initialDirectory,
                std::wstring& selectedDirectory)
{
    IFileOpenDialog* dialog = nullptr;
    HRESULT result = CoCreateInstance(
        CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER,
        IID_IFileOpenDialog, reinterpret_cast<void**>(&dialog));
    if (FAILED(result) || dialog == nullptr) {
        return false;
    }

    DWORD options = 0;
    if (SUCCEEDED(dialog->GetOptions(&options))) {
        dialog->SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM |
                           FOS_PATHMUSTEXIST);
    }

    if (!initialDirectory.empty()) {
        IShellItem* folder = nullptr;
        if (SUCCEEDED(SHCreateItemFromParsingName(
                initialDirectory.c_str(), nullptr, IID_IShellItem,
                reinterpret_cast<void**>(&folder))) &&
            folder != nullptr) {
            dialog->SetFolder(folder);
            folder->Release();
        }
    }

    bool picked = false;
    result = dialog->Show(owner);
    if (SUCCEEDED(result)) {
        IShellItem* item = nullptr;
        if (SUCCEEDED(dialog->GetResult(&item)) && item != nullptr) {
            PWSTR path = nullptr;
            if (SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &path)) &&
                path != nullptr) {
                selectedDirectory = path;
                CoTaskMemFree(path);
                picked = true;
            }
            item->Release();
        }
    }

    dialog->Release();
    return picked;
}

class App {
public:
    int Run(HINSTANCE instance, int showCommand);

private:
    static LRESULT CALLBACK StaticWindowProc(HWND window,
                                             UINT message,
                                             WPARAM wParam,
                                             LPARAM lParam);
    LRESULT HandleMessage(UINT message, WPARAM wParam, LPARAM lParam);

    bool CreateMainWindow(HINSTANCE instance, int showCommand);
    void CreateControls();
    void ApplyFonts();
    void Layout();
    void CreateGdiResources();
    void RebuildThemeBrushes();
    ui::Theme CurrentTheme() const;
    void ApplyTheme();
    void ToggleTheme();
    void UpdatePageVisibility();
    void SetPage(Page page);
    void PaintWindow(HDC deviceContext);
    void DrawOwnerButton(const DRAWITEMSTRUCT& item);
    int HitTestChrome(POINT point) const;
    void OnChromeClick(int action);
    void SampleRates();
    void OnStatsTimer();

    void LoadSettings();
    void SaveSettings();
    void RefreshPorts();
    void UpdateControlAvailability();

    void OnOpenOrClose();
    bool StartSession();
    void CompleteOpen(const SessionConfig& config, HANDLE port);
    void StopSession();
    void ReaderLoop(SessionConfig config);
    void WriterLoop();
    bool QueueSend(const std::string& payload, std::wstring& error);
    bool WritePayloadSync(const std::string& payload,
                          std::wstring& error);
    bool ReadSessionConfig(SessionConfig& config, std::wstring& error);
    void EnableConfiguration(bool enabled);

    void AppendEntries(std::vector<DisplayEntry>&& entries);
    void AppendTextToLog(const std::wstring& text);
    void RebuildFilteredDisplay();
    void OnFilterEdited();
    void ApplyFilterNow();
    void UpdateFilterStatus();
    void OnSendClicked();
    void SendCurrentContent(bool timed);
    bool BuildSendPayloadFromControls(std::string& payload,
                                      std::wstring& error);
    bool GetSendInterval(int& interval, std::wstring& error);
    void OnTimedSendToggled();
    void OnSendIntervalChanged();
    void ApplySendIntervalChange();
    void StopTimedSend(bool updateStatus);
    void UpdateSendTimedStatus();
    void ClearDisplay();
    void UpdateFooter();
    void UpdateFooterTooltip();
    void SetStatus(const std::wstring& text);
    void ShowError(const std::wstring& title, const std::wstring& message);

    void BrowseForDirectory();
    void ResetDefaultDirectory();
    void OpenLogDirectory();
    std::wstring SelectedDirectory() const;
    std::wstring SelectedComboText(HWND combo) const;
    int SelectedPortNumber() const;
    int Scale(int value) const;

    HINSTANCE instance_ = nullptr;
    HWND hwnd_ = nullptr;
    HFONT uiFont_ = nullptr;
    HFONT logFont_ = nullptr;
    HBRUSH windowBrush_ = nullptr;
    HBRUSH whiteBrush_ = nullptr;
    HWND tooltip_ = nullptr;
    int dpi_ = 96;
    ULONG_PTR gdiplusToken_ = 0;
    Page page_ = Page::Receive;
    bool darkTheme_ = false;
    bool pinned_ = false;
    int hoverAction_ = kActionNone;
    bool trackingMouse_ = false;
    RECT searchRect_{};
    RECT btnThemeRect_{};
    RECT btnPinRect_{};
    RECT btnMinRect_{};
    RECT btnMaxRect_{};
    RECT btnCloseRect_{};
    RECT connectionPillRect_{};
    RECT navTabRects_[static_cast<int>(Page::Count)]{};
    RECT metricRects_[4]{};
    RECT leftCardRect_{};
    RECT rightCardRect_{};
    RECT tipRect_{};
    RECT quickChipRects_[kQuickChipCount]{};

    HWND portCombo_ = nullptr;
    HWND refreshButton_ = nullptr;
    HWND baudCombo_ = nullptr;
    HWND dataBitsCombo_ = nullptr;
    HWND parityCombo_ = nullptr;
    HWND stopBitsCombo_ = nullptr;
    HWND flowCombo_ = nullptr;
    HWND encodingCombo_ = nullptr;
    HWND modeCombo_ = nullptr;
    HWND rawCheck_ = nullptr;
    HWND autoScrollCheck_ = nullptr;
    HWND idleCombo_ = nullptr;
    HWND dirEdit_ = nullptr;
    HWND browseButton_ = nullptr;
    HWND defaultDirButton_ = nullptr;
    HWND openDirButton_ = nullptr;
    HWND openButton_ = nullptr;
    HWND clearButton_ = nullptr;
    HWND statusLabel_ = nullptr;
    HWND filterModeCombo_ = nullptr;
    HWND filterEdit_ = nullptr;
    HWND filterCaseCheck_ = nullptr;
    HWND filterClearButton_ = nullptr;
    HWND filterStatusLabel_ = nullptr;
    HWND sendEdit_ = nullptr;
    HWND sendButton_ = nullptr;
    HWND sendClearButton_ = nullptr;
    HWND timedSendCheck_ = nullptr;
    HWND sendIntervalCombo_ = nullptr;
    HWND sendHexCheck_ = nullptr;
    HWND sendNewlineCombo_ = nullptr;
    HWND sendStatusLabel_ = nullptr;
    HWND logEdit_ = nullptr;
    HWND footerLabel_ = nullptr;

    std::vector<SerialPortInfo> ports_;
    PersistedSettings settings_;
    std::wstring settingsPath_;
    std::wstring defaultExportDir_;
    std::wstring exportDir_;
    std::wstring lastLogPath_;
    std::wstring lastRawPath_;
    std::wstring footerTooltip_;
    std::deque<DisplayEntry> history_;
    size_t historyCharacters_ = 0;
    size_t displayedCount_ = 0;
    MessageFilter currentFilter_;
    std::wstring filterError_;
    bool controlsReady_ = false;

    bool opening_ = false;
    bool sessionActive_ = false;
    HANDLE port_ = INVALID_HANDLE_VALUE;
    HANDLE stopEvent_ = nullptr;
    HANDLE sendEvent_ = nullptr;
    HANDLE logFile_ = INVALID_HANDLE_VALUE;
    HANDLE rawFile_ = INVALID_HANDLE_VALUE;
    std::thread openThread_;
    std::thread reader_;
    std::thread writer_;
    std::mutex sendMutex_;
    std::deque<std::string> sendQueue_;
    size_t queuedSendBytes_ = 0;
    std::atomic<uint64_t> receivedBytes_{0};
    std::atomic<uint64_t> entryCount_{0};
    std::atomic<uint64_t> sentBytes_{0};
    SessionConfig pendingConfig_{};
    SessionConfig activeConfig_{};
    std::chrono::steady_clock::time_point lastRateSample_{};
    std::chrono::steady_clock::time_point sessionStarted_{};
    uint64_t lastRxSample_ = 0;
    uint64_t lastTxSample_ = 0;
    double rxRate_ = 0.0;
    double txRate_ = 0.0;
    std::deque<double> rxRateHistory_;
    std::deque<double> txRateHistory_;
};

int App::Run(HINSTANCE instance, int showCommand)
{
    instance_ = instance;
    defaultExportDir_ = DefaultExportDirectory();
    exportDir_ = defaultExportDir_;
    settingsPath_ = SettingsFilePath();
    LoadSettings();
    darkTheme_ = settings_.darkTheme;

    Gdiplus::GdiplusStartupInput gdiplusInput;
    if (Gdiplus::GdiplusStartup(&gdiplusToken_, &gdiplusInput, nullptr) !=
        Gdiplus::Ok) {
        return 1;
    }

    const HRESULT comResult =
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED |
                                   COINIT_DISABLE_OLE1DDE);
    INITCOMMONCONTROLSEX commonControls{};
    commonControls.dwSize = sizeof(commonControls);
    commonControls.dwICC =
        ICC_STANDARD_CLASSES | ICC_WIN95_CLASSES | ICC_BAR_CLASSES;
    InitCommonControlsEx(&commonControls);

    CreateGdiResources();

    WNDCLASSEXW windowClass{};
    windowClass.cbSize = sizeof(windowClass);
    windowClass.style = CS_HREDRAW | CS_VREDRAW;
    windowClass.lpfnWndProc = &App::StaticWindowProc;
    windowClass.hInstance = instance_;
    windowClass.hIcon = static_cast<HICON>(LoadImageW(
        instance_, MAKEINTRESOURCEW(IDI_APP), IMAGE_ICON,
        GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON),
        LR_DEFAULTCOLOR));
    windowClass.hIconSm = static_cast<HICON>(LoadImageW(
        instance_, MAKEINTRESOURCEW(IDI_APP), IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON),
        LR_DEFAULTCOLOR));
    windowClass.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    windowClass.hbrBackground = nullptr;
    windowClass.lpszClassName = L"SerialLogStudioMainWindow";
    RegisterClassExW(&windowClass);

    if (!CreateMainWindow(instance_, showCommand)) {
        Gdiplus::GdiplusShutdown(gdiplusToken_);
        gdiplusToken_ = 0;
        if (SUCCEEDED(comResult)) {
            CoUninitialize();
        }
        return 1;
    }

    RefreshPorts();
    Layout();
    UpdateFooter();
    ShowWindow(hwnd_, showCommand);
    UpdateWindow(hwnd_);
    SetFocus(ports_.empty() ? refreshButton_ : portCombo_);
    CollapseComboSelection(baudCombo_);
    CollapseComboSelection(sendIntervalCombo_);

    MSG message{};
    int exitCode = 0;
    while (GetMessageW(&message, nullptr, 0, 0) > 0) {
        if (message.message == WM_KEYDOWN &&
            (GetKeyState(VK_CONTROL) & 0x8000) != 0) {
            if (message.wParam >= L'1' &&
                message.wParam < L'1' + static_cast<WPARAM>(Page::Count)) {
                SetPage(static_cast<Page>(message.wParam - L'1'));
                continue;
            }
            if (message.wParam == L'F') {
                SetPage(Page::Receive);
                SetFocus(filterEdit_);
                continue;
            }
        }
        if (!IsDialogMessageW(hwnd_, &message)) {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    exitCode = static_cast<int>(message.wParam);

    if (uiFont_ != nullptr) {
        DeleteObject(uiFont_);
        uiFont_ = nullptr;
    }
    if (logFont_ != nullptr) {
        DeleteObject(logFont_);
        logFont_ = nullptr;
    }
    if (windowBrush_ != nullptr) {
        DeleteObject(windowBrush_);
        windowBrush_ = nullptr;
    }
    if (whiteBrush_ != nullptr) {
        DeleteObject(whiteBrush_);
        whiteBrush_ = nullptr;
    }
    if (gdiplusToken_ != 0) {
        Gdiplus::GdiplusShutdown(gdiplusToken_);
        gdiplusToken_ = 0;
    }
    if (SUCCEEDED(comResult)) {
        CoUninitialize();
    }
    return exitCode;
}

LRESULT CALLBACK App::StaticWindowProc(HWND window,
                                       UINT message,
                                       WPARAM wParam,
                                       LPARAM lParam)
{
    App* app =
        reinterpret_cast<App*>(GetWindowLongPtrW(window, GWLP_USERDATA));
    if (message == WM_NCCREATE) {
        const auto* create =
            reinterpret_cast<const CREATESTRUCTW*>(lParam);
        app = static_cast<App*>(create->lpCreateParams);
        SetWindowLongPtrW(window, GWLP_USERDATA,
                          reinterpret_cast<LONG_PTR>(app));
        if (app != nullptr) {
            app->hwnd_ = window;
        }
    }

    if (app != nullptr) {
        return app->HandleMessage(message, wParam, lParam);
    }
    return DefWindowProcW(window, message, wParam, lParam);
}

LRESULT App::HandleMessage(UINT message, WPARAM wParam, LPARAM lParam)
{
    switch (message) {
    case WM_CREATE:
        CreateControls();
        return 0;
    case WM_GETMINMAXINFO: {
        auto* info = reinterpret_cast<MINMAXINFO*>(lParam);
        RECT minimum{0, 0, Scale(1080), Scale(560)};
        AdjustWindowRectEx(&minimum, WS_OVERLAPPEDWINDOW, FALSE, 0);
        info->ptMinTrackSize.x = minimum.right - minimum.left;
        info->ptMinTrackSize.y = minimum.bottom - minimum.top;
        return 0;
    }
    case WM_SIZE:
        if (wParam != SIZE_MINIMIZED) {
            Layout();
        }
        return 0;
    case WM_COMMAND: {
        const int controlId = LOWORD(wParam);
        const int notification = HIWORD(wParam);
        if (controlId == IDC_FILTER_EDIT && notification == EN_CHANGE) {
            OnFilterEdited();
            return 0;
        }
        if (controlId == IDC_FILTER_MODE && notification == CBN_SELCHANGE) {
            ApplyFilterNow();
            return 0;
        }
        if (controlId == IDC_SEND_INTERVAL &&
            (notification == EN_CHANGE || notification == CBN_SELCHANGE)) {
            OnSendIntervalChanged();
            return 0;
        }
        if (notification == BN_CLICKED) {
            switch (controlId) {
            case IDC_REFRESH:
                RefreshPorts();
                return 0;
            case IDC_BROWSE_DIR:
                BrowseForDirectory();
                return 0;
            case IDC_DEFAULT_DIR:
                ResetDefaultDirectory();
                return 0;
            case IDC_OPEN_DIR:
                OpenLogDirectory();
                return 0;
            case IDC_OPEN_CLOSE:
                OnOpenOrClose();
                return 0;
            case IDC_CLEAR:
                ClearDisplay();
                return 0;
            case IDC_FILTER_CASE:
                ApplyFilterNow();
                return 0;
            case IDC_FILTER_CLEAR:
                SetWindowTextW(filterEdit_, L"");
                ApplyFilterNow();
                return 0;
            case IDC_SEND_BUTTON:
                OnSendClicked();
                return 0;
            case IDC_SEND_CLEAR:
                SetWindowTextW(sendEdit_, L"");
                SetFocus(sendEdit_);
                return 0;
            case IDC_TIMED_SEND:
                OnTimedSendToggled();
                return 0;
            default:
                break;
            }
        }
        return 0;
    }
    case WM_TIMER:
        if (wParam == kStatsTimer) {
            UpdateFooter();
        } else if (wParam == kFilterTimer) {
            KillTimer(hwnd_, kFilterTimer);
            ApplyFilterNow();
        } else if (wParam == kSendTimer) {
            if (sessionActive_) {
                SendCurrentContent(true);
            } else {
                StopTimedSend(false);
            }
        } else if (wParam == kSendIntervalTimer) {
            KillTimer(hwnd_, kSendIntervalTimer);
            ApplySendIntervalChange();
        }
        return 0;
    case kMsgData: {
        std::unique_ptr<UiBatch> batch(
            reinterpret_cast<UiBatch*>(lParam));
        if (batch) {
            AppendEntries(std::move(batch->entries));
        }
        return 0;
    }
    case kMsgError: {
        std::unique_ptr<std::wstring> error(
            reinterpret_cast<std::wstring*>(lParam));
        const std::wstring errorText =
            error ? *error : L"发生未知的串口错误。";
        StopSession();
        SetStatus(L"已停止：发生错误");
        std::wstring messageText = errorText;
        if (!lastLogPath_.empty()) {
            messageText += L"\n\n已采集的数据保存在：\n" + lastLogPath_;
        }
        ShowError(L"采集已停止", messageText);
        return 0;
    }
    case kMsgOpened: {
        std::unique_ptr<OpenResult> result(
            reinterpret_cast<OpenResult*>(lParam));
        if (opening_ && openThread_.joinable()) {
            openThread_.join();
        }
        if (!opening_) {
            if (result && result->port != INVALID_HANDLE_VALUE) {
                CloseHandle(result->port);
            }
            return 0;
        }
        opening_ = false;
        SetWindowTextW(openButton_, L"打开串口");
        if (wParam == 0 || !result ||
            result->port == INVALID_HANDLE_VALUE) {
            UpdateControlAvailability();
            SetStatus(ports_.empty()
                          ? L"未发现串口。蓝牙设备请先配对，USB-TTL 请确认驱动已安装。"
                          : L"就绪。选择串口后点击“打开串口”，数据会自动写入日志。");
            ShowError(L"无法打开串口",
                      result && !result->error.empty()
                          ? result->error
                          : L"串口打开失败。");
            return 0;
        }
        CompleteOpen(pendingConfig_, result->port);
        return 0;
    }
    case kMsgSent:
        UpdateFooter();
        if (sessionActive_) {
            SetStatus(L"已发送 " +
                      std::to_wstring(static_cast<uint64_t>(wParam)) +
                      L" 字节。");
        }
        return 0;
    case kMsgSendError: {
        std::unique_ptr<std::wstring> error(
            reinterpret_cast<std::wstring*>(lParam));
        if (!sessionActive_) {
            return 0;
        }
        const bool timed =
            SendMessageW(timedSendCheck_, BM_GETCHECK, 0, 0) ==
            BST_CHECKED;
        if (timed) {
            StopTimedSend(false);
        }
        ShowError(timed ? L"定时发送已停止" : L"发送失败",
                  error && !error->empty() ? *error : L"发送失败。");
        return 0;
    }
    case WM_CTLCOLORSTATIC: {
        HDC deviceContext = reinterpret_cast<HDC>(wParam);
        HWND control = reinterpret_cast<HWND>(lParam);
        if (control == logEdit_ || control == dirEdit_) {
            SetBkColor(deviceContext, RGB(255, 255, 255));
            SetTextColor(deviceContext, RGB(20, 28, 38));
            return reinterpret_cast<LRESULT>(whiteBrush_);
        }
        SetBkColor(deviceContext, GetSysColor(COLOR_WINDOW));
        SetTextColor(deviceContext,
                     control == filterStatusLabel_ && !filterError_.empty()
                         ? RGB(190, 40, 40)
                         : GetSysColor(COLOR_WINDOWTEXT));
        return reinterpret_cast<LRESULT>(windowBrush_);
    }
    case WM_CLOSE:
        if (opening_ && openThread_.joinable()) {
            openThread_.detach();
            opening_ = false;
        }
        if (sessionActive_) {
            StopSession();
        }
        SaveSettings();
        DestroyWindow(hwnd_);
        return 0;
    case WM_DESTROY: {
        if (tooltip_ != nullptr) {
            DestroyWindow(tooltip_);
            tooltip_ = nullptr;
        }
        MSG pending{};
        while (PeekMessageW(&pending, hwnd_, kMsgData, kMsgSendError,
                            PM_REMOVE)) {
            if (pending.message == kMsgData) {
                delete reinterpret_cast<UiBatch*>(pending.lParam);
            } else if (pending.message == kMsgError ||
                       pending.message == kMsgSendError) {
                delete reinterpret_cast<std::wstring*>(pending.lParam);
            } else if (pending.message == kMsgOpened) {
                auto* result =
                    reinterpret_cast<OpenResult*>(pending.lParam);
                if (result != nullptr &&
                    result->port != INVALID_HANDLE_VALUE) {
                    CloseHandle(result->port);
                }
                delete result;
            }
        }
        PostQuitMessage(0);
        return 0;
    }
    default:
        return DefWindowProcW(hwnd_, message, wParam, lParam);
    }
}

bool App::CreateMainWindow(HINSTANCE instance, int)
{
    RECT workArea{};
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &workArea, 0);

    RECT desired{0, 0, Scale(1180), Scale(780)};
    AdjustWindowRectEx(&desired, WS_OVERLAPPEDWINDOW, FALSE, 0);
    const int width = std::min<int>(desired.right - desired.left,
                                    workArea.right - workArea.left);
    const int height = std::min<int>(desired.bottom - desired.top,
                                     workArea.bottom - workArea.top);
    const int x = workArea.left + (workArea.right - workArea.left - width) / 2;
    const int y =
        workArea.top + (workArea.bottom - workArea.top - height) / 2;

    hwnd_ = CreateWindowExW(
        0, L"SerialLogStudioMainWindow",
        L"SerialLog Studio — 串口日志采集器", WS_OVERLAPPEDWINDOW,
        x, y, width, height, nullptr, nullptr, instance, this);
    return hwnd_ != nullptr;
}

void App::CreateGdiResources()
{
    HDC screen = GetDC(nullptr);
    dpi_ = screen != nullptr ? GetDeviceCaps(screen, LOGPIXELSX) : 96;
    if (screen != nullptr) {
        ReleaseDC(nullptr, screen);
    }

    uiFont_ = CreateFontW(
        -MulDiv(9, dpi_, 72), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
        DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY, DEFAULT_PITCH | FF_SWISS, L"Microsoft YaHei UI");
    logFont_ = CreateFontW(
        -MulDiv(10, dpi_, 72), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
        DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY, FIXED_PITCH | FF_MODERN, L"Consolas");
    windowBrush_ =
        CreateSolidBrush(GetSysColor(COLOR_WINDOW));
    whiteBrush_ = CreateSolidBrush(RGB(255, 255, 255));
}

void App::CreateControls()
{
    auto create = [this](DWORD extendedStyle,
                         const wchar_t* className,
                         const wchar_t* text,
                         DWORD style,
                         int controlId) -> HWND {
        return CreateWindowExW(
            extendedStyle, className, text,
            style | WS_CHILD | WS_VISIBLE, 0, 0, 10, 10, hwnd_,
            reinterpret_cast<HMENU>(
                static_cast<INT_PTR>(controlId)),
            instance_, nullptr);
    };

    const DWORD staticStyle = SS_LEFT | SS_CENTERIMAGE;
    const DWORD comboStyle =
        WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST;
    const DWORD buttonStyle = WS_TABSTOP | BS_PUSHBUTTON;

    create(0, L"STATIC", L"串口", staticStyle, IDC_PORT_LABEL);
    portCombo_ = create(0, L"COMBOBOX", L"", comboStyle, IDC_PORT_COMBO);
    refreshButton_ =
        create(0, L"BUTTON", L"刷新", buttonStyle, IDC_REFRESH);

    create(0, L"STATIC", L"波特率", staticStyle, IDC_BAUD_LABEL);
    baudCombo_ = create(
        0, L"COMBOBOX", L"",
        WS_TABSTOP | CBS_DROPDOWN | CBS_AUTOHSCROLL | WS_VSCROLL,
        IDC_BAUD_COMBO);
    create(0, L"STATIC", L"数据位", staticStyle, IDC_DATABITS_LABEL);
    dataBitsCombo_ =
        create(0, L"COMBOBOX", L"", comboStyle, IDC_DATABITS_COMBO);
    create(0, L"STATIC", L"校验", staticStyle, IDC_PARITY_LABEL);
    parityCombo_ =
        create(0, L"COMBOBOX", L"", comboStyle, IDC_PARITY_COMBO);
    create(0, L"STATIC", L"停止位", staticStyle, IDC_STOPBITS_LABEL);
    stopBitsCombo_ =
        create(0, L"COMBOBOX", L"", comboStyle, IDC_STOPBITS_COMBO);
    create(0, L"STATIC", L"流控", staticStyle, IDC_FLOW_LABEL);
    flowCombo_ =
        create(0, L"COMBOBOX", L"", comboStyle, IDC_FLOW_COMBO);

    create(0, L"STATIC", L"编码", staticStyle, IDC_ENCODING_LABEL);
    encodingCombo_ =
        create(0, L"COMBOBOX", L"", comboStyle, IDC_ENCODING_COMBO);
    create(0, L"STATIC", L"显示", staticStyle, IDC_MODE_LABEL);
    modeCombo_ =
        create(0, L"COMBOBOX", L"", comboStyle, IDC_MODE_COMBO);
    rawCheck_ = create(
        0, L"BUTTON", L"同时保存原始数据 (.bin)",
        WS_TABSTOP | BS_AUTOCHECKBOX, IDC_SAVE_RAW);
    autoScrollCheck_ = create(
        0, L"BUTTON", L"自动滚动",
        WS_TABSTOP | BS_AUTOCHECKBOX, IDC_AUTOSCROLL);
    create(0, L"STATIC", L"空闲断行", staticStyle, IDC_IDLE_LABEL);
    idleCombo_ =
        create(0, L"COMBOBOX", L"", comboStyle, IDC_IDLE_COMBO);

    create(0, L"STATIC", L"导出目录", staticStyle, IDC_DIR_LABEL);
    dirEdit_ = create(
        WS_EX_CLIENTEDGE, L"EDIT", L"",
        WS_TABSTOP | ES_AUTOHSCROLL | ES_READONLY, IDC_DIR_EDIT);
    browseButton_ =
        create(0, L"BUTTON", L"选择目录…", buttonStyle, IDC_BROWSE_DIR);
    defaultDirButton_ =
        create(0, L"BUTTON", L"默认目录", buttonStyle, IDC_DEFAULT_DIR);
    openDirButton_ =
        create(0, L"BUTTON", L"打开目录", buttonStyle, IDC_OPEN_DIR);

    openButton_ =
        create(0, L"BUTTON", L"打开串口", buttonStyle, IDC_OPEN_CLOSE);
    clearButton_ =
        create(0, L"BUTTON", L"清空显示", buttonStyle, IDC_CLEAR);
    statusLabel_ = create(
        0, L"STATIC", L"正在初始化…",
        SS_LEFT | SS_CENTERIMAGE | SS_ENDELLIPSIS, IDC_STATUS_LABEL);

    create(0, L"STATIC", L"显示筛选", staticStyle, IDC_FILTER_LABEL);
    filterModeCombo_ =
        create(0, L"COMBOBOX", L"", comboStyle, IDC_FILTER_MODE);
    filterEdit_ = create(
        WS_EX_CLIENTEDGE, L"EDIT", L"",
        WS_TABSTOP | ES_AUTOHSCROLL, IDC_FILTER_EDIT);
    SendMessageW(filterEdit_, EM_SETCUEBANNER, TRUE,
                 reinterpret_cast<LPARAM>(
                     L"例如：[SENSOR] 或 error|warn；正则示例：^\\[WARN\\]"));
    filterCaseCheck_ = create(
        0, L"BUTTON", L"区分大小写",
        WS_TABSTOP | BS_AUTOCHECKBOX, IDC_FILTER_CASE);
    filterClearButton_ =
        create(0, L"BUTTON", L"清除筛选", buttonStyle, IDC_FILTER_CLEAR);
    filterStatusLabel_ = create(
        0, L"STATIC", L"",
        SS_LEFT | SS_CENTERIMAGE | SS_ENDELLIPSIS, IDC_FILTER_STATUS);

    logEdit_ = create(
        WS_EX_CLIENTEDGE, L"EDIT", L"",
        WS_TABSTOP | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL |
            ES_READONLY | ES_NOHIDESEL,
        IDC_LOG_EDIT);
    SendMessageW(logEdit_, EM_SETLIMITTEXT,
                 static_cast<WPARAM>(0x7FFFFFFE), 0);
    SendMessageW(logEdit_, EM_SETMARGINS,
                 EC_LEFTMARGIN | EC_RIGHTMARGIN,
                 MAKELPARAM(Scale(6), Scale(6)));

    create(0, L"STATIC", L"发送区", staticStyle, IDC_SEND_LABEL);
    sendButton_ =
        create(0, L"BUTTON", L"发送", buttonStyle, IDC_SEND_BUTTON);
    sendClearButton_ =
        create(0, L"BUTTON", L"清空发送", buttonStyle, IDC_SEND_CLEAR);
    timedSendCheck_ = create(
        0, L"BUTTON", L"定时发送",
        WS_TABSTOP | BS_AUTOCHECKBOX, IDC_TIMED_SEND);
    create(0, L"STATIC", L"间隔(ms)", staticStyle,
           IDC_SEND_INTERVAL_LABEL);
    sendIntervalCombo_ = create(
        0, L"COMBOBOX", L"",
        WS_TABSTOP | CBS_DROPDOWN | CBS_AUTOHSCROLL | WS_VSCROLL,
        IDC_SEND_INTERVAL);
    sendHexCheck_ = create(
        0, L"BUTTON", L"HEX 发送",
        WS_TABSTOP | BS_AUTOCHECKBOX, IDC_SEND_HEX);
    create(0, L"STATIC", L"追加换行", staticStyle,
           IDC_SEND_NEWLINE_LABEL);
    sendNewlineCombo_ =
        create(0, L"COMBOBOX", L"", comboStyle, IDC_SEND_NEWLINE);
    sendStatusLabel_ = create(
        0, L"STATIC", L"",
        SS_LEFT | SS_CENTERIMAGE | SS_ENDELLIPSIS, IDC_SEND_STATUS);
    sendEdit_ = create(
        WS_EX_CLIENTEDGE, L"EDIT", L"",
        WS_TABSTOP | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL |
            ES_WANTRETURN,
        IDC_SEND_EDIT);
    SendMessageW(sendEdit_, EM_SETLIMITTEXT,
                 static_cast<WPARAM>(1000000), 0);
    SendMessageW(sendEdit_, EM_SETMARGINS,
                 EC_LEFTMARGIN | EC_RIGHTMARGIN,
                 MAKELPARAM(Scale(6), Scale(6)));

    footerLabel_ = create(
        0, L"STATIC", L"",
        SS_LEFT | SS_CENTERIMAGE | SS_ENDELLIPSIS, IDC_FOOTER_LABEL);

    tooltip_ = CreateWindowExW(
        WS_EX_TOPMOST, TOOLTIPS_CLASSW, nullptr,
        WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, CW_USEDEFAULT,
        CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, hwnd_, nullptr,
        instance_, nullptr);
    if (tooltip_ != nullptr) {
        SendMessageW(tooltip_, TTM_SETMAXTIPWIDTH, 0, Scale(720));
        TOOLINFOW toolInfo{};
        toolInfo.cbSize = sizeof(toolInfo);
        toolInfo.uFlags = TTF_IDISHWND | TTF_SUBCLASS;
        toolInfo.hwnd = hwnd_;
        toolInfo.uId = reinterpret_cast<UINT_PTR>(footerLabel_);
        toolInfo.lpszText = const_cast<LPWSTR>(L"日志文件信息");
        SendMessageW(tooltip_, TTM_ADDTOOLW, 0,
                     reinterpret_cast<LPARAM>(&toolInfo));
    }

    const wchar_t* baudRates[] = {
        L"9600",     L"19200",   L"38400",   L"57600",   L"115200",
        L"230400",   L"460800",  L"921600",  L"1000000", L"1500000",
        L"2000000",  L"3000000"};
    for (const wchar_t* rate : baudRates) {
        SendMessageW(baudCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(rate));
    }
    SetWindowTextW(baudCombo_, std::to_wstring(settings_.baud).c_str());
    CollapseComboSelection(baudCombo_);

    const wchar_t* dataBits[] = {L"8", L"7", L"6", L"5"};
    for (const wchar_t* item : dataBits) {
        SendMessageW(dataBitsCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    const int dataBitsIndex =
        settings_.dataBits == 8 ? 0
        : settings_.dataBits == 7 ? 1
        : settings_.dataBits == 6 ? 2
                                  : 3;
    SendMessageW(dataBitsCombo_, CB_SETCURSEL, dataBitsIndex, 0);

    const wchar_t* parityItems[] = {
        L"无 (None)", L"奇校验 (Odd)", L"偶校验 (Even)", L"Mark",
        L"Space"};
    for (const wchar_t* item : parityItems) {
        SendMessageW(parityCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    SendMessageW(parityCombo_, CB_SETCURSEL,
                 std::clamp(settings_.parity, 0, 4), 0);

    const wchar_t* stopItems[] = {L"1", L"1.5", L"2"};
    for (const wchar_t* item : stopItems) {
        SendMessageW(stopBitsCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    SendMessageW(stopBitsCombo_, CB_SETCURSEL,
                 std::clamp(settings_.stopBits, 0, 2), 0);

    const wchar_t* flowItems[] = {
        L"无", L"RTS/CTS 硬件流控", L"XON/XOFF 软件流控"};
    for (const wchar_t* item : flowItems) {
        SendMessageW(flowCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    SendMessageW(flowCombo_, CB_SETCURSEL,
                 std::clamp(settings_.flow, 0, 2), 0);

    const wchar_t* encodingItems[] = {L"UTF-8", L"GB18030（兼容 GBK）"};
    for (const wchar_t* item : encodingItems) {
        SendMessageW(encodingCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    SendMessageW(encodingCombo_, CB_SETCURSEL,
                 std::clamp(settings_.encoding, 0, 1), 0);

    const wchar_t* modeItems[] = {L"文本（按行）", L"HEX（十六进制）"};
    for (const wchar_t* item : modeItems) {
        SendMessageW(modeCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    SendMessageW(modeCombo_, CB_SETCURSEL,
                 std::clamp(settings_.mode, 0, 1), 0);

    const wchar_t* idleItems[] = {
        L"200 ms", L"300 ms", L"500 ms", L"1000 ms"};
    for (const wchar_t* item : idleItems) {
        SendMessageW(idleCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    SendMessageW(idleCombo_, CB_SETCURSEL,
                 std::clamp(settings_.idleIndex, 0, 3), 0);

    const wchar_t* filterModes[] = {
        L"包含关键字", L"排除关键字", L"正则表达式"};
    for (const wchar_t* item : filterModes) {
        SendMessageW(filterModeCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    SendMessageW(filterModeCombo_, CB_SETCURSEL,
                 std::clamp(settings_.filterMode, 0, 2), 0);
    SetWindowTextW(filterEdit_, settings_.filterPattern.c_str());
    SendMessageW(filterCaseCheck_, BM_SETCHECK,
                 settings_.filterCaseSensitive ? BST_CHECKED : BST_UNCHECKED,
                 0);

    const wchar_t* sendIntervals[] = {
        L"10",   L"20",   L"50",   L"100",  L"200",
        L"500",  L"1000", L"2000", L"5000", L"10000"};
    for (const wchar_t* item : sendIntervals) {
        SendMessageW(sendIntervalCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    SetWindowTextW(sendIntervalCombo_,
                   std::to_wstring(settings_.sendInterval).c_str());
    CollapseComboSelection(sendIntervalCombo_);

    const wchar_t* newlineItems[] = {
        L"无", L"CRLF (\\r\\n)", L"LF (\\n)", L"CR (\\r)"};
    for (const wchar_t* item : newlineItems) {
        SendMessageW(sendNewlineCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(item));
    }
    SendMessageW(sendNewlineCombo_, CB_SETCURSEL,
                 std::clamp(settings_.sendNewline, 0, 3), 0);
    SendMessageW(sendHexCheck_, BM_SETCHECK,
                 settings_.sendHex ? BST_CHECKED : BST_UNCHECKED, 0);
    SendMessageW(timedSendCheck_, BM_SETCHECK, BST_UNCHECKED, 0);

    SendMessageW(rawCheck_, BM_SETCHECK,
                 settings_.saveRaw ? BST_CHECKED : BST_UNCHECKED, 0);
    SendMessageW(autoScrollCheck_, BM_SETCHECK,
                 settings_.autoScroll ? BST_CHECKED : BST_UNCHECKED, 0);
    SetWindowTextW(dirEdit_, exportDir_.c_str());

    ApplyFonts();
    CollapseComboSelection(baudCombo_);
    CollapseComboSelection(sendIntervalCombo_);
    controlsReady_ = true;
    ApplyFilterNow();
    UpdateSendTimedStatus();
}

void App::ApplyFonts()
{
    EnumChildWindows(
        hwnd_,
        [](HWND child, LPARAM parameter) -> BOOL {
            auto* app = reinterpret_cast<App*>(parameter);
            SendMessageW(
                child, WM_SETFONT,
                reinterpret_cast<WPARAM>(child == app->logEdit_
                                             ? app->logFont_
                                             : app->uiFont_),
                TRUE);
            return TRUE;
        },
        reinterpret_cast<LPARAM>(this));
}

void App::Layout()
{
    if (hwnd_ == nullptr) {
        return;
    }
    RECT client{};
    GetClientRect(hwnd_, &client);
    const int width = client.right - client.left;
    const int height = client.bottom - client.top;
    if (width <= 0 || height <= 0) {
        return;
    }

    const int margin = Scale(12);
    const int gap = Scale(6);
    const int labelGap = Scale(4);
    const int groupGap = Scale(14);
    const int rowHeight = Scale(24);
    const int comboHeight = Scale(220);

    auto place = [this](HWND control, int x, int y, int w, int h) {
        if (control != nullptr) {
            MoveWindow(control, x, y, w, h, TRUE);
        }
    };
    auto placeCombo = [&](HWND control, int x, int y, int w) {
        place(control, x, y, w, comboHeight);
    };

    int x = margin;
    const int row1Y = Scale(12);
    place(GetDlgItem(hwnd_, IDC_PORT_LABEL), x, row1Y, Scale(34),
          rowHeight);
    x += Scale(34) + labelGap;
    placeCombo(portCombo_, x, row1Y, Scale(250));
    x += Scale(250) + gap;
    place(refreshButton_, x, row1Y, Scale(64), rowHeight);
    x += Scale(64) + groupGap;
    place(GetDlgItem(hwnd_, IDC_BAUD_LABEL), x, row1Y, Scale(48),
          rowHeight);
    x += Scale(48) + labelGap;
    placeCombo(baudCombo_, x, row1Y, Scale(94));
    x += Scale(94) + groupGap;
    place(GetDlgItem(hwnd_, IDC_DATABITS_LABEL), x, row1Y, Scale(48),
          rowHeight);
    x += Scale(48) + labelGap;
    placeCombo(dataBitsCombo_, x, row1Y, Scale(48));
    x += Scale(48) + groupGap;
    place(GetDlgItem(hwnd_, IDC_PARITY_LABEL), x, row1Y, Scale(34),
          rowHeight);
    x += Scale(34) + labelGap;
    placeCombo(parityCombo_, x, row1Y, Scale(72));
    x += Scale(72) + groupGap;
    place(GetDlgItem(hwnd_, IDC_STOPBITS_LABEL), x, row1Y, Scale(48),
          rowHeight);
    x += Scale(48) + labelGap;
    placeCombo(stopBitsCombo_, x, row1Y, Scale(52));
    x += Scale(52) + groupGap;
    place(GetDlgItem(hwnd_, IDC_FLOW_LABEL), x, row1Y, Scale(34),
          rowHeight);
    x += Scale(34) + labelGap;
    placeCombo(flowCombo_, x, row1Y,
               std::max(Scale(128), width - margin - x));

    x = margin;
    const int row2Y = Scale(46);
    place(GetDlgItem(hwnd_, IDC_ENCODING_LABEL), x, row2Y, Scale(34),
          rowHeight);
    x += Scale(34) + labelGap;
    placeCombo(encodingCombo_, x, row2Y, Scale(145));
    x += Scale(145) + groupGap;
    place(GetDlgItem(hwnd_, IDC_MODE_LABEL), x, row2Y, Scale(34),
          rowHeight);
    x += Scale(34) + labelGap;
    placeCombo(modeCombo_, x, row2Y, Scale(130));
    x += Scale(130) + Scale(18);
    place(rawCheck_, x, row2Y, Scale(225), rowHeight);
    x += Scale(225) + Scale(18);
    place(autoScrollCheck_, x, row2Y, Scale(100), rowHeight);
    x += Scale(100) + Scale(18);
    place(GetDlgItem(hwnd_, IDC_IDLE_LABEL), x, row2Y, Scale(64),
          rowHeight);
    x += Scale(64) + labelGap;
    placeCombo(idleCombo_, x, row2Y, Scale(92));

    const int row3Y = Scale(80);
    const int browseWidth = Scale(92);
    const int defaultWidth = Scale(80);
    const int openDirWidth = Scale(86);
    x = margin;
    place(GetDlgItem(hwnd_, IDC_DIR_LABEL), x, row3Y, Scale(64),
          rowHeight);
    x += Scale(64) + labelGap;
    const int buttonsWidth =
        browseWidth + gap + defaultWidth + gap + openDirWidth;
    const int editWidth =
        std::max(Scale(180), width - margin - x - buttonsWidth - gap);
    place(dirEdit_, x, row3Y, editWidth, rowHeight);
    x += editWidth + gap;
    place(browseButton_, x, row3Y, browseWidth, rowHeight);
    x += browseWidth + gap;
    place(defaultDirButton_, x, row3Y, defaultWidth, rowHeight);
    x += defaultWidth + gap;
    place(openDirButton_, x, row3Y, openDirWidth, rowHeight);

    const int row4Y = Scale(114);
    x = margin;
    place(openButton_, x, row4Y, Scale(112), Scale(27));
    x += Scale(112) + gap;
    place(clearButton_, x, row4Y, Scale(96), Scale(27));
    x += Scale(96) + Scale(12);
    place(statusLabel_, x, row4Y, std::max(Scale(100), width - margin - x),
          Scale(27));

    const int row5Y = Scale(150);
    const int filterCaseWidth = Scale(96);
    const int filterClearWidth = Scale(84);
    const int filterStatusWidth = Scale(156);
    x = margin;
    place(GetDlgItem(hwnd_, IDC_FILTER_LABEL), x, row5Y, Scale(64),
          rowHeight);
    x += Scale(64) + labelGap;
    placeCombo(filterModeCombo_, x, row5Y, Scale(118));
    x += Scale(118) + gap;
    const int filterFixedWidth =
        filterCaseWidth + gap + filterClearWidth + gap +
        filterStatusWidth + gap;
    const int filterEditWidth =
        std::max(Scale(180), width - margin - x - filterFixedWidth);
    place(filterEdit_, x, row5Y, filterEditWidth, rowHeight);
    x += filterEditWidth + gap;
    place(filterCaseCheck_, x, row5Y, filterCaseWidth, rowHeight);
    x += filterCaseWidth + gap;
    place(filterClearButton_, x, row5Y, filterClearWidth, rowHeight);
    x += filterClearWidth + gap;
    place(filterStatusLabel_, x, row5Y, filterStatusWidth, rowHeight);

    const int footerY = height - margin - rowHeight;
    const int logTop = Scale(188);
    const int sendPanelHeight = Scale(106);
    const int sendTop = footerY - Scale(8) - sendPanelHeight;
    const int logHeight =
        std::max(Scale(100), sendTop - Scale(8) - logTop);
    place(logEdit_, margin, logTop, width - margin * 2, logHeight);

    x = margin;
    place(GetDlgItem(hwnd_, IDC_SEND_LABEL), x, sendTop, Scale(56),
          rowHeight);
    x += Scale(56) + labelGap;
    place(sendButton_, x, sendTop, Scale(80), rowHeight);
    x += Scale(80) + gap;
    place(sendClearButton_, x, sendTop, Scale(88), rowHeight);
    x += Scale(88) + groupGap;
    place(timedSendCheck_, x, sendTop, Scale(88), rowHeight);
    x += Scale(88) + groupGap;
    place(GetDlgItem(hwnd_, IDC_SEND_INTERVAL_LABEL), x, sendTop,
          Scale(62), rowHeight);
    x += Scale(62) + labelGap;
    placeCombo(sendIntervalCombo_, x, sendTop, Scale(86));
    x += Scale(86) + groupGap;
    place(sendHexCheck_, x, sendTop, Scale(86), rowHeight);
    x += Scale(86) + groupGap;
    place(GetDlgItem(hwnd_, IDC_SEND_NEWLINE_LABEL), x, sendTop,
          Scale(62), rowHeight);
    x += Scale(62) + labelGap;
    placeCombo(sendNewlineCombo_, x, sendTop, Scale(132));
    x += Scale(132) + gap;
    place(sendStatusLabel_, x, sendTop,
          std::max(Scale(80), width - margin - x), rowHeight);
    place(sendEdit_, margin, sendTop + Scale(30), width - margin * 2,
          std::max(Scale(50), sendPanelHeight - Scale(30)));
    place(footerLabel_, margin, footerY, width - margin * 2, rowHeight);
}

void App::LoadSettings()
{
    const int baud = ReadIniInt(L"Baud", 115200, settingsPath_);
    settings_.baud = baud >= 1 && baud <= 4000000 ? baud : 115200;
    settings_.port =
        std::clamp(ReadIniInt(L"Port", 0, settingsPath_), 0, 256);
    settings_.dataBits =
        std::clamp(ReadIniInt(L"DataBits", 8, settingsPath_), 5, 8);
    settings_.parity =
        std::clamp(ReadIniInt(L"Parity", 0, settingsPath_), 0, 4);
    settings_.stopBits =
        std::clamp(ReadIniInt(L"StopBits", 0, settingsPath_), 0, 2);
    settings_.flow =
        std::clamp(ReadIniInt(L"Flow", 0, settingsPath_), 0, 2);
    settings_.encoding =
        std::clamp(ReadIniInt(L"Encoding", 0, settingsPath_), 0, 1);
    settings_.mode =
        std::clamp(ReadIniInt(L"DisplayMode", 0, settingsPath_), 0, 1);
    settings_.idleIndex =
        std::clamp(ReadIniInt(L"IdleIndex", 1, settingsPath_), 0, 3);
    settings_.saveRaw = ReadIniInt(L"SaveRaw", 1, settingsPath_) != 0;
    settings_.autoScroll =
        ReadIniInt(L"AutoScroll", 1, settingsPath_) != 0;
    settings_.filterMode =
        std::clamp(ReadIniInt(L"FilterMode", 0, settingsPath_), 0, 2);
    settings_.filterCaseSensitive =
        ReadIniInt(L"FilterCase", 0, settingsPath_) != 0;
    settings_.filterPattern = ReadIniString(L"FilterPattern", settingsPath_);
    settings_.sendNewline =
        std::clamp(ReadIniInt(L"SendNewline", 1, settingsPath_), 0, 3);
    settings_.sendHex = ReadIniInt(L"SendHex", 0, settingsPath_) != 0;
    const int sendInterval =
        ReadIniInt(L"SendInterval", 1000, settingsPath_);
    settings_.sendInterval =
        sendInterval >= 10 && sendInterval <= 3600000 ? sendInterval : 1000;

    const std::wstring storedDirectory =
        Trim(ReadIniString(L"ExportDir", settingsPath_));
    exportDir_ =
        storedDirectory.empty() ? defaultExportDir_ : storedDirectory;
}

void App::SaveSettings()
{
    if (portCombo_ == nullptr) {
        return;
    }

    const int selectedPort = SelectedPortNumber();
    if (selectedPort > 0) {
        settings_.port = selectedPort;
    }

    int baud = settings_.baud;
    if (ParseInteger(SelectedComboText(baudCombo_), baud) && baud >= 1 &&
        baud <= 4000000) {
        settings_.baud = baud;
    }

    static constexpr int kDataBitsByIndex[] = {8, 7, 6, 5};
    const int dataBitsIndex = static_cast<int>(
        SendMessageW(dataBitsCombo_, CB_GETCURSEL, 0, 0));
    if (dataBitsIndex >= 0 && dataBitsIndex < 4) {
        settings_.dataBits = kDataBitsByIndex[dataBitsIndex];
    }
    settings_.parity = std::max(
        0, static_cast<int>(
               SendMessageW(parityCombo_, CB_GETCURSEL, 0, 0)));
    settings_.stopBits = std::max(
        0, static_cast<int>(
               SendMessageW(stopBitsCombo_, CB_GETCURSEL, 0, 0)));
    settings_.flow = std::max(
        0, static_cast<int>(
               SendMessageW(flowCombo_, CB_GETCURSEL, 0, 0)));
    settings_.encoding = std::max(
        0, static_cast<int>(
               SendMessageW(encodingCombo_, CB_GETCURSEL, 0, 0)));
    settings_.mode = std::max(
        0, static_cast<int>(
               SendMessageW(modeCombo_, CB_GETCURSEL, 0, 0)));
    settings_.idleIndex = std::max(
        0, static_cast<int>(
               SendMessageW(idleCombo_, CB_GETCURSEL, 0, 0)));
    settings_.saveRaw =
        SendMessageW(rawCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;
    settings_.autoScroll =
        SendMessageW(autoScrollCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;
    settings_.filterMode = std::max(
        0, static_cast<int>(
               SendMessageW(filterModeCombo_, CB_GETCURSEL, 0, 0)));
    settings_.filterCaseSensitive =
        SendMessageW(filterCaseCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;
    wchar_t filterBuffer[4096]{};
    GetWindowTextW(filterEdit_, filterBuffer, 4096);
    settings_.filterPattern = filterBuffer;
    settings_.sendNewline = std::max(
        0, static_cast<int>(
               SendMessageW(sendNewlineCombo_, CB_GETCURSEL, 0, 0)));
    settings_.sendHex =
        SendMessageW(sendHexCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;
    int sendInterval = settings_.sendInterval;
    if (ParseInteger(SelectedComboText(sendIntervalCombo_), sendInterval) &&
        sendInterval >= 10 && sendInterval <= 3600000) {
        settings_.sendInterval = sendInterval;
    }
    settings_.exportDir = exportDir_;

    WriteIniValue(L"Port", std::to_wstring(settings_.port), settingsPath_);
    WriteIniValue(L"Baud", std::to_wstring(settings_.baud), settingsPath_);
    WriteIniValue(L"DataBits", std::to_wstring(settings_.dataBits),
                  settingsPath_);
    WriteIniValue(L"Parity", std::to_wstring(settings_.parity),
                  settingsPath_);
    WriteIniValue(L"StopBits", std::to_wstring(settings_.stopBits),
                  settingsPath_);
    WriteIniValue(L"Flow", std::to_wstring(settings_.flow), settingsPath_);
    WriteIniValue(L"Encoding", std::to_wstring(settings_.encoding),
                  settingsPath_);
    WriteIniValue(L"DisplayMode", std::to_wstring(settings_.mode),
                  settingsPath_);
    WriteIniValue(L"IdleIndex", std::to_wstring(settings_.idleIndex),
                  settingsPath_);
    WriteIniValue(L"SaveRaw", settings_.saveRaw ? L"1" : L"0",
                  settingsPath_);
    WriteIniValue(L"AutoScroll", settings_.autoScroll ? L"1" : L"0",
                  settingsPath_);
    WriteIniValue(L"FilterMode", std::to_wstring(settings_.filterMode),
                  settingsPath_);
    WriteIniValue(L"FilterCase",
                  settings_.filterCaseSensitive ? L"1" : L"0",
                  settingsPath_);
    WriteIniValue(L"FilterPattern", settings_.filterPattern, settingsPath_);
    WriteIniValue(L"SendNewline", std::to_wstring(settings_.sendNewline),
                  settingsPath_);
    WriteIniValue(L"SendHex", settings_.sendHex ? L"1" : L"0",
                  settingsPath_);
    WriteIniValue(L"SendInterval",
                  std::to_wstring(settings_.sendInterval), settingsPath_);
    WriteIniValue(L"ExportDir", settings_.exportDir, settingsPath_);
}

void App::RefreshPorts()
{
    if (sessionActive_ || opening_) {
        return;
    }

    int preferredPort = SelectedPortNumber();
    if (preferredPort == 0) {
        preferredPort = settings_.port;
    }

    ports_ = seriallog::EnumerateSerialPorts();
    SendMessageW(portCombo_, CB_RESETCONTENT, 0, 0);

    int selectedIndex = -1;
    for (size_t index = 0; index < ports_.size(); ++index) {
        const int itemIndex = static_cast<int>(SendMessageW(
            portCombo_, CB_ADDSTRING, 0,
            reinterpret_cast<LPARAM>(ports_[index].displayName.c_str())));
        SendMessageW(portCombo_, CB_SETITEMDATA,
                     static_cast<WPARAM>(itemIndex),
                     static_cast<LPARAM>(ports_[index].comNumber));
        if (ports_[index].comNumber == preferredPort) {
            selectedIndex = itemIndex;
        }
    }

    if (ports_.empty()) {
        SendMessageW(portCombo_, CB_ADDSTRING, 0,
                     reinterpret_cast<LPARAM>(
                         L"未发现串口（请检查连接后点击刷新）"));
        SendMessageW(portCombo_, CB_SETCURSEL, 0, 0);
        SendMessageW(portCombo_, CB_SETITEMDATA, 0, 0);
        settings_.port = 0;
        SetStatus(L"未发现串口。蓝牙设备请先配对，USB-TTL 请确认驱动已安装。");
    } else {
        if (selectedIndex < 0) {
            selectedIndex = 0;
        }
        SendMessageW(portCombo_, CB_SETCURSEL,
                     static_cast<WPARAM>(selectedIndex), 0);
        settings_.port = ports_[static_cast<size_t>(selectedIndex)].comNumber;
        SetStatus(L"就绪。选择串口后点击“打开串口”，数据会自动写入日志。");
    }
    UpdateControlAvailability();
}

void App::UpdateControlAvailability()
{
    const bool configured = !sessionActive_ && !opening_;
    EnableWindow(portCombo_, configured && !ports_.empty());
    EnableWindow(refreshButton_, configured);
    EnableWindow(baudCombo_, configured);
    EnableWindow(dataBitsCombo_, configured);
    EnableWindow(parityCombo_, configured);
    EnableWindow(stopBitsCombo_, configured);
    EnableWindow(flowCombo_, configured);
    EnableWindow(encodingCombo_, configured);
    EnableWindow(modeCombo_, configured);
    EnableWindow(rawCheck_, configured);
    EnableWindow(idleCombo_, configured);
    EnableWindow(browseButton_, configured);
    EnableWindow(defaultDirButton_, configured);
    EnableWindow(openButton_,
                 sessionActive_ || (!opening_ && !ports_.empty()));
    EnableWindow(clearButton_, TRUE);
    EnableWindow(autoScrollCheck_, TRUE);
    EnableWindow(openDirButton_, TRUE);
    EnableWindow(dirEdit_, TRUE);
    EnableWindow(sendButton_, sessionActive_);
    EnableWindow(timedSendCheck_, sessionActive_);
    EnableWindow(sendIntervalCombo_, sessionActive_);
    EnableWindow(sendEdit_, TRUE);
    EnableWindow(sendClearButton_, TRUE);
    EnableWindow(sendHexCheck_, TRUE);
    EnableWindow(sendNewlineCombo_, TRUE);
    CollapseComboSelection(baudCombo_);
    CollapseComboSelection(sendIntervalCombo_);
}

void App::EnableConfiguration(bool enabled)
{
    (void)enabled;
    UpdateControlAvailability();
}

std::wstring App::SelectedComboText(HWND combo) const
{
    wchar_t buffer[256]{};
    GetWindowTextW(combo, buffer, 256);
    return buffer;
}

int App::SelectedPortNumber() const
{
    if (portCombo_ == nullptr) {
        return 0;
    }
    const int selection = static_cast<int>(
        SendMessageW(portCombo_, CB_GETCURSEL, 0, 0));
    if (selection == CB_ERR) {
        return 0;
    }
    const LPARAM data =
        SendMessageW(portCombo_, CB_GETITEMDATA,
                     static_cast<WPARAM>(selection), 0);
    if (data == CB_ERR) {
        return 0;
    }
    return static_cast<int>(data);
}

std::wstring App::SelectedDirectory() const
{
    wchar_t buffer[4096]{};
    GetWindowTextW(dirEdit_, buffer, 4096);
    std::wstring directory = Trim(buffer);
    return directory.empty() ? defaultExportDir_ : directory;
}

int App::Scale(int value) const
{
    return MulDiv(value, dpi_, 96);
}

bool App::ReadSessionConfig(SessionConfig& config, std::wstring& error)
{
    config = SessionConfig{};
    config.serial.comNumber = SelectedPortNumber();
    if (config.serial.comNumber <= 0) {
        error = L"请先选择一个可用的串口。";
        return false;
    }

    int baud = 0;
    if (!ParseInteger(SelectedComboText(baudCombo_), baud) || baud < 1 ||
        baud > 4000000) {
        error = L"波特率必须是 1 到 4000000 之间的整数。";
        return false;
    }
    config.serial.baudRate = baud;

    static constexpr int kDataBits[] = {8, 7, 6, 5};
    const int dataBitsIndex = std::max(
        0, static_cast<int>(
               SendMessageW(dataBitsCombo_, CB_GETCURSEL, 0, 0)));
    config.serial.dataBits =
        kDataBits[std::clamp(dataBitsIndex, 0, 3)];
    config.serial.parity = std::clamp(
        static_cast<int>(SendMessageW(parityCombo_, CB_GETCURSEL, 0, 0)),
        0, 4);
    config.serial.stopBits = std::clamp(
        static_cast<int>(
            SendMessageW(stopBitsCombo_, CB_GETCURSEL, 0, 0)),
        0, 2);
    config.serial.flow = std::clamp(
        static_cast<int>(SendMessageW(flowCombo_, CB_GETCURSEL, 0, 0)),
        0, 2);

    config.encoding =
        SendMessageW(encodingCombo_, CB_GETCURSEL, 0, 0) == 1
            ? TextEncoding::Gb18030
            : TextEncoding::Utf8;
    config.mode =
        SendMessageW(modeCombo_, CB_GETCURSEL, 0, 0) == 1
            ? DisplayMode::Hex
            : DisplayMode::Text;
    static constexpr int kIdleTimes[] = {200, 300, 500, 1000};
    const int idleIndex = std::clamp(
        static_cast<int>(SendMessageW(idleCombo_, CB_GETCURSEL, 0, 0)),
        0, 3);
    config.idleMs = kIdleTimes[idleIndex];
    config.saveRaw =
        SendMessageW(rawCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;
    config.autoScroll =
        SendMessageW(autoScrollCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;
    config.directory = SelectedDirectory();

    config.portLabel = L"COM" + std::to_wstring(config.serial.comNumber);
    for (const SerialPortInfo& port : ports_) {
        if (port.comNumber == config.serial.comNumber) {
            config.portLabel = port.displayName;
            break;
        }
    }

    static constexpr wchar_t kParityLetters[] = {L'N', L'O', L'E', L'M',
                                                  L'S'};
    static constexpr const wchar_t* kStopLabels[] = {L"1", L"1.5", L"2"};
    static constexpr const wchar_t* kFlowLabels[] = {
        L"None", L"RTS/CTS", L"XON/XOFF"};
    config.serialSummary =
        std::to_wstring(config.serial.baudRate) + L" " +
        std::to_wstring(config.serial.dataBits) +
        kParityLetters[config.serial.parity] +
        kStopLabels[config.serial.stopBits] + L" | Flow: " +
        kFlowLabels[config.serial.flow];
    return true;
}

void App::OnOpenOrClose()
{
    if (opening_) {
        return;
    }
    if (sessionActive_) {
        StopSession();
    } else {
        StartSession();
    }
}

bool App::StartSession()
{
    if (sessionActive_ || opening_) {
        return false;
    }

    SessionConfig config;
    std::wstring error;
    if (!ReadSessionConfig(config, error)) {
        ShowError(L"无法开始采集", error);
        return false;
    }

    pendingConfig_ = config;
    opening_ = true;
    UpdateControlAvailability();
    SetWindowTextW(openButton_, L"正在打开…");
    SetStatus(L"正在打开 " + config.portLabel +
              L"（蓝牙连接可能需要几秒）…");
    UpdateWindow(hwnd_);

    try {
        const HWND window = hwnd_;
        const SerialConfig serial = config.serial;
        openThread_ = std::thread([window, serial]() {
            HANDLE port = INVALID_HANDLE_VALUE;
            std::wstring openError;
            const bool ok =
                seriallog::OpenSerialPort(serial, port, openError);
            auto* result = new OpenResult{port, openError};
            if (!PostMessageW(window, kMsgOpened, ok ? 1 : 0,
                              reinterpret_cast<LPARAM>(result))) {
                if (port != INVALID_HANDLE_VALUE) {
                    CloseHandle(port);
                }
                delete result;
            }
        });
    } catch (const std::system_error& threadError) {
        opening_ = false;
        UpdateControlAvailability();
        SetWindowTextW(openButton_, L"打开串口");
        SetStatus(ports_.empty()
                      ? L"未发现串口。蓝牙设备请先配对，USB-TTL 请确认驱动已安装。"
                      : L"就绪。选择串口后点击“打开串口”，数据会自动写入日志。");
        ShowError(L"无法开始采集",
                  L"无法创建串口打开线程：" +
                      seriallog::Utf8ToWide(threadError.what()));
        return false;
    }
    return true;
}

void App::CompleteOpen(const SessionConfig& config, HANDLE port)
{
    std::wstring error;
    const LocalTime started = seriallog::NowLocal();
    const std::wstring baseName =
        seriallog::MakeLogBaseName(config.serial.comNumber, started);
    HANDLE logFile = INVALID_HANDLE_VALUE;
    HANDLE rawFile = INVALID_HANDLE_VALUE;
    std::wstring logPath;
    std::wstring rawPath;
    if (!CreateUniqueSessionFiles(config.directory, baseName, config.saveRaw,
                                  logFile, rawFile, logPath, rawPath,
                                  error)) {
        CloseHandle(port);
        UpdateControlAvailability();
        SetStatus(L"就绪。选择串口后点击“打开串口”，数据会自动写入日志。");
        ShowError(L"无法创建日志", error);
        return;
    }

    const std::wstring rawName =
        rawPath.empty() ? std::wstring()
                        : fs::path(rawPath).filename().wstring();
    const std::wstring header = seriallog::BuildLogHeader(
        started.Iso8601(), config.portLabel, config.serialSummary,
        config.encoding, config.mode, config.idleMs, rawName);
    std::string headerUtf8;
    headerUtf8.push_back(static_cast<char>(0xEF));
    headerUtf8.push_back(static_cast<char>(0xBB));
    headerUtf8.push_back(static_cast<char>(0xBF));
    headerUtf8 += seriallog::WideToUtf8(header);

    DWORD writeError = 0;
    if (!WriteAllBytes(logFile, headerUtf8, writeError)) {
        CloseHandle(logFile);
        if (rawFile != INVALID_HANDLE_VALUE) {
            CloseHandle(rawFile);
        }
        DeleteFileW(logPath.c_str());
        if (!rawPath.empty()) {
            DeleteFileW(rawPath.c_str());
        }
        CloseHandle(port);
        UpdateControlAvailability();
        SetStatus(L"就绪。选择串口后点击“打开串口”，数据会自动写入日志。");
        ShowError(L"无法写入日志",
                  L"日志文件写入失败：" +
                      seriallog::FormatSystemError(writeError));
        return;
    }

    HANDLE stopEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    HANDLE sendEvent =
        CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (stopEvent == nullptr || sendEvent == nullptr) {
        const DWORD eventError = GetLastError();
        if (stopEvent != nullptr) {
            CloseHandle(stopEvent);
        }
        if (sendEvent != nullptr) {
            CloseHandle(sendEvent);
        }
        CloseHandle(logFile);
        if (rawFile != INVALID_HANDLE_VALUE) {
            CloseHandle(rawFile);
        }
        DeleteFileW(logPath.c_str());
        if (!rawPath.empty()) {
            DeleteFileW(rawPath.c_str());
        }
        CloseHandle(port);
        UpdateControlAvailability();
        SetStatus(L"就绪。选择串口后点击“打开串口”，数据会自动写入日志。");
        ShowError(L"无法开始采集",
                  L"无法创建串口线程事件：" +
                      seriallog::FormatSystemError(eventError));
        return;
    }

    port_ = port;
    logFile_ = logFile;
    rawFile_ = rawFile;
    stopEvent_ = stopEvent;
    sendEvent_ = sendEvent;
    activeConfig_ = config;
    lastLogPath_ = logPath;
    lastRawPath_ = rawPath;
    receivedBytes_.store(0, std::memory_order_relaxed);
    entryCount_.store(0, std::memory_order_relaxed);
    sentBytes_.store(0, std::memory_order_relaxed);
    {
        std::lock_guard<std::mutex> lock(sendMutex_);
        sendQueue_.clear();
        queuedSendBytes_ = 0;
    }

    try {
        reader_ = std::thread(&App::ReaderLoop, this, config);
    } catch (const std::system_error& threadError) {
        CloseHandle(stopEvent_);
        stopEvent_ = nullptr;
        CloseHandle(sendEvent_);
        sendEvent_ = nullptr;
        CloseHandle(logFile_);
        logFile_ = INVALID_HANDLE_VALUE;
        if (rawFile_ != INVALID_HANDLE_VALUE) {
            CloseHandle(rawFile_);
            rawFile_ = INVALID_HANDLE_VALUE;
        }
        CloseHandle(port_);
        port_ = INVALID_HANDLE_VALUE;
        DeleteFileW(logPath.c_str());
        if (!rawPath.empty()) {
            DeleteFileW(rawPath.c_str());
        }
        UpdateControlAvailability();
        SetStatus(L"就绪。选择串口后点击“打开串口”，数据会自动写入日志。");
        ShowError(L"无法开始采集",
                  L"无法创建串口接收线程：" +
                      seriallog::Utf8ToWide(threadError.what()));
        return;
    }

    try {
        writer_ = std::thread(&App::WriterLoop, this);
    } catch (const std::system_error& threadError) {
        SetEvent(stopEvent_);
        reader_.join();
        CloseHandle(stopEvent_);
        stopEvent_ = nullptr;
        CloseHandle(sendEvent_);
        sendEvent_ = nullptr;
        CloseHandle(logFile_);
        logFile_ = INVALID_HANDLE_VALUE;
        if (rawFile_ != INVALID_HANDLE_VALUE) {
            CloseHandle(rawFile_);
            rawFile_ = INVALID_HANDLE_VALUE;
        }
        CloseHandle(port_);
        port_ = INVALID_HANDLE_VALUE;
        DeleteFileW(logPath.c_str());
        if (!rawPath.empty()) {
            DeleteFileW(rawPath.c_str());
        }
        UpdateControlAvailability();
        SetStatus(L"就绪。选择串口后点击“打开串口”，数据会自动写入日志。");
        ShowError(L"无法开始采集",
                  L"无法创建串口发送线程：" +
                      seriallog::Utf8ToWide(threadError.what()));
        return;
    }

    sessionActive_ = true;
    ClearDisplay();
    SetWindowTextW(openButton_, L"关闭串口");
    SetStatus(L"正在采集…");
    EnableConfiguration(false);
    UpdateFooter();
    SaveSettings();
    SetTimer(hwnd_, kStatsTimer, 250, nullptr);
}

void App::StopSession()
{
    if (!sessionActive_) {
        return;
    }

    StopTimedSend(false);
    if (stopEvent_ != nullptr) {
        SetEvent(stopEvent_);
    }
    if (sendEvent_ != nullptr) {
        SetEvent(sendEvent_);
    }
    if (writer_.joinable()) {
        writer_.join();
    }
    if (reader_.joinable()) {
        reader_.join();
    }
    {
        std::lock_guard<std::mutex> lock(sendMutex_);
        sendQueue_.clear();
        queuedSendBytes_ = 0;
    }

    if (logFile_ != INVALID_HANDLE_VALUE) {
        const std::wstring footer = seriallog::BuildLogFooter(
            seriallog::NowLocal().Iso8601(),
            receivedBytes_.load(std::memory_order_relaxed),
            entryCount_.load(std::memory_order_relaxed));
        DWORD ignored = 0;
        WriteAllBytes(logFile_, seriallog::WideToUtf8(footer), ignored);
        FlushFileBuffers(logFile_);
        CloseHandle(logFile_);
        logFile_ = INVALID_HANDLE_VALUE;
    }
    if (rawFile_ != INVALID_HANDLE_VALUE) {
        FlushFileBuffers(rawFile_);
        CloseHandle(rawFile_);
        rawFile_ = INVALID_HANDLE_VALUE;
    }
    if (port_ != INVALID_HANDLE_VALUE) {
        CloseHandle(port_);
        port_ = INVALID_HANDLE_VALUE;
    }
    if (stopEvent_ != nullptr) {
        CloseHandle(stopEvent_);
        stopEvent_ = nullptr;
    }
    if (sendEvent_ != nullptr) {
        CloseHandle(sendEvent_);
        sendEvent_ = nullptr;
    }

    sessionActive_ = false;
    KillTimer(hwnd_, kStatsTimer);
    SetWindowTextW(openButton_, L"打开串口");
    UpdateControlAvailability();
    SetStatus(L"已停止，日志已保存。");
    UpdateFooter();
}

void App::ReaderLoop(SessionConfig config)
{
    constexpr size_t kReadBufferSize = 8192;
    std::vector<uint8_t> readBuffer(kReadBufferSize);

    LineAssembler lineAssembler;
    HexDumper hexDumper;
    bool failed = false;
    std::wstring failureMessage;
    std::vector<DisplayEntry> uiEntries;

    auto queueDisplay = [&](const std::wstring& message,
                            const std::wstring& formatted) {
        uiEntries.push_back(DisplayEntry{message, formatted});
    };
    auto flushDisplay = [&]() {
        if (uiEntries.empty()) {
            return;
        }
        auto* batch = new UiBatch{std::move(uiEntries)};
        uiEntries.clear();
        if (!PostMessageW(hwnd_, kMsgData, 0,
                          reinterpret_cast<LPARAM>(batch))) {
            delete batch;
        }
    };
    auto writeLogEntry = [&](const std::wstring& formatted) -> bool {
        DWORD errorCode = 0;
        if (!WriteAllBytes(logFile_, seriallog::WideToUtf8(formatted),
                           errorCode)) {
            failureMessage =
                L"写入日志失败：" +
                seriallog::FormatSystemError(errorCode);
            failed = true;
            return false;
        }
        entryCount_.fetch_add(1, std::memory_order_relaxed);
        return true;
    };
    auto emitTextLine = [&](const std::string& rawLine) {
        if (failed || rawLine.empty()) {
            return;
        }
        const std::wstring decoded =
            seriallog::DecodeBytes(rawLine, config.encoding);
        const std::wstring sanitized = seriallog::SanitizeText(decoded);
        if (sanitized.empty()) {
            return;
        }
        const std::wstring formatted = seriallog::MakeTimestampedLine(
            seriallog::NowLocal().Timestamp(), sanitized);
        if (writeLogEntry(formatted)) {
            queueDisplay(sanitized, formatted);
        }
    };
    auto emitHexChunk = [&](uint64_t offset, const uint8_t* data,
                            size_t size) {
        if (failed) {
            return;
        }
        const std::wstring timestamp = seriallog::NowLocal().Timestamp();
        const std::wstring formatted =
            seriallog::MakeHexLine(timestamp, offset, data, size);
        std::wstring message = formatted;
        const size_t prefixLength = timestamp.size() + 3;
        if (message.size() > prefixLength) {
            message.erase(0, prefixLength);
        }
        if (message.size() >= 2 &&
            message.compare(message.size() - 2, 2, L"\r\n") == 0) {
            message.resize(message.size() - 2);
        }
        if (writeLogEntry(formatted)) {
            queueDisplay(message, formatted);
        }
    };
    auto processBytes = [&](const uint8_t* data, size_t size) {
        receivedBytes_.fetch_add(size, std::memory_order_relaxed);
        if (rawFile_ != INVALID_HANDLE_VALUE) {
            const std::string raw(reinterpret_cast<const char*>(data), size);
            DWORD errorCode = 0;
            if (!WriteAllBytes(rawFile_, raw, errorCode)) {
                failureMessage =
                    L"写入原始数据文件失败：" +
                    seriallog::FormatSystemError(errorCode);
                failed = true;
                return;
            }
        }

        if (config.mode == DisplayMode::Text) {
            lineAssembler.Feed(data, size, emitTextLine);
        } else {
            hexDumper.Feed(data, size, emitHexChunk);
        }
        flushDisplay();
    };
    auto flushIdle = [&]() {
        if (failed) {
            return;
        }
        if (config.mode == DisplayMode::Text) {
            if (lineAssembler.HasPending()) {
                lineAssembler.Flush(emitTextLine);
            }
        } else if (hexDumper.HasPending()) {
            hexDumper.Flush(emitHexChunk);
        }
        flushDisplay();
    };
    auto hasPendingData = [&]() {
        return config.mode == DisplayMode::Text
                   ? lineAssembler.HasPending()
                   : hexDumper.HasPending();
    };

    auto steadyNow = []() { return std::chrono::steady_clock::now(); };
    auto lastReceived = steadyNow();

    while (WaitForSingleObject(stopEvent_, 0) != WAIT_OBJECT_0 && !failed) {
        DWORD received = 0;
        const BOOL readOk =
            ReadFile(port_, readBuffer.data(),
                     static_cast<DWORD>(readBuffer.size()), &received,
                     nullptr);
        if (readOk) {
            if (received > 0) {
                lastReceived = steadyNow();
                processBytes(readBuffer.data(), received);
            } else if (hasPendingData() &&
                       steadyNow() - lastReceived >=
                           std::chrono::milliseconds(config.idleMs)) {
                flushIdle();
            }
            continue;
        }

        const DWORD readError = GetLastError();
        if (WaitForSingleObject(stopEvent_, 0) == WAIT_OBJECT_0) {
            break;
        }
        failureMessage =
            L"读取串口失败：" +
            seriallog::FormatSystemError(readError);
        failed = true;
        break;
    }

    if (!failed) {
        flushIdle();
    }

    if (failed &&
        WaitForSingleObject(stopEvent_, 0) != WAIT_OBJECT_0) {
        auto* message = new std::wstring(failureMessage);
        if (!PostMessageW(hwnd_, kMsgError, 0,
                          reinterpret_cast<LPARAM>(message))) {
            delete message;
        }
    }
}

void App::AppendEntries(std::vector<DisplayEntry>&& entries)
{
    if (entries.empty() || logEdit_ == nullptr) {
        return;
    }

    std::wstring appendText;
    size_t appendedCount = 0;
    for (DisplayEntry& entry : entries) {
        if (currentFilter_.ShouldShow(entry.message)) {
            appendText += entry.formatted;
            ++appendedCount;
        }
        historyCharacters_ += entry.formatted.size();
        history_.push_back(std::move(entry));
    }

    bool trimmed = false;
    while (historyCharacters_ > kMaxHistoryCharacters && !history_.empty()) {
        historyCharacters_ -= history_.front().formatted.size();
        history_.pop_front();
        trimmed = true;
    }

    if (trimmed) {
        while (historyCharacters_ > kKeepHistoryCharacters &&
               !history_.empty()) {
            historyCharacters_ -= history_.front().formatted.size();
            history_.pop_front();
        }
        RebuildFilteredDisplay();
        UpdateFilterStatus();
        return;
    }

    if (!appendText.empty()) {
        AppendTextToLog(appendText);
    }
    displayedCount_ += appendedCount;
    UpdateFilterStatus();
}

void App::AppendTextToLog(const std::wstring& text)
{
    if (text.empty() || logEdit_ == nullptr) {
        return;
    }

    const bool followTail =
        SendMessageW(autoScrollCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;
    const int firstVisible = static_cast<int>(
        SendMessageW(logEdit_, EM_GETFIRSTVISIBLELINE, 0, 0));
    const int length = GetWindowTextLengthW(logEdit_);

    SendMessageW(logEdit_, EM_SETSEL, static_cast<WPARAM>(length),
                 static_cast<LPARAM>(length));
    SendMessageW(logEdit_, EM_REPLACESEL, FALSE,
                 reinterpret_cast<LPARAM>(text.c_str()));

    if (followTail) {
        SendMessageW(logEdit_, EM_SCROLLCARET, 0, 0);
    } else {
        const int currentFirst = static_cast<int>(
            SendMessageW(logEdit_, EM_GETFIRSTVISIBLELINE, 0, 0));
        SendMessageW(logEdit_, EM_LINESCROLL, 0,
                     firstVisible - currentFirst);
    }
}

void App::RebuildFilteredDisplay()
{
    if (logEdit_ == nullptr) {
        return;
    }

    std::wstring output;
    output.reserve(std::min(historyCharacters_, kMaxHistoryCharacters));
    size_t shown = 0;
    for (const DisplayEntry& entry : history_) {
        if (currentFilter_.ShouldShow(entry.message)) {
            output += entry.formatted;
            ++shown;
        }
    }

    const bool followTail =
        SendMessageW(autoScrollCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;
    SendMessageW(logEdit_, WM_SETREDRAW, FALSE, 0);
    SetWindowTextW(logEdit_, output.c_str());
    SendMessageW(logEdit_, WM_SETREDRAW, TRUE, 0);
    InvalidateRect(logEdit_, nullptr, TRUE);
    displayedCount_ = shown;

    if (followTail) {
        const int length = GetWindowTextLengthW(logEdit_);
        SendMessageW(logEdit_, EM_SETSEL, static_cast<WPARAM>(length),
                     static_cast<LPARAM>(length));
        SendMessageW(logEdit_, EM_SCROLLCARET, 0, 0);
    } else {
        SendMessageW(logEdit_, EM_SETSEL, 0, 0);
        SendMessageW(logEdit_, EM_SCROLLCARET, 0, 0);
    }
}

void App::OnFilterEdited()
{
    if (!controlsReady_ || hwnd_ == nullptr) {
        return;
    }
    KillTimer(hwnd_, kFilterTimer);
    SetTimer(hwnd_, kFilterTimer, 250, nullptr);
}

void App::ApplyFilterNow()
{
    if (!controlsReady_ || filterModeCombo_ == nullptr ||
        filterEdit_ == nullptr || filterCaseCheck_ == nullptr) {
        return;
    }
    KillTimer(hwnd_, kFilterTimer);

    const int modeIndex = std::clamp(
        static_cast<int>(
            SendMessageW(filterModeCombo_, CB_GETCURSEL, 0, 0)),
        0, 2);
    wchar_t pattern[4096]{};
    GetWindowTextW(filterEdit_, pattern, 4096);
    const bool caseSensitive =
        SendMessageW(filterCaseCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;

    std::wstring error;
    if (!currentFilter_.Configure(static_cast<FilterMode>(modeIndex),
                                  pattern, caseSensitive, error)) {
        filterError_ =
            error.empty() ? std::wstring(L"筛选表达式无效") : error;
        UpdateFilterStatus();
        return;
    }

    filterError_.clear();
    RebuildFilteredDisplay();
    UpdateFilterStatus();
}

void App::UpdateFilterStatus()
{
    if (filterStatusLabel_ == nullptr) {
        return;
    }

    if (!filterError_.empty()) {
        SetWindowTextW(filterStatusLabel_, filterError_.c_str());
    } else {
        const std::wstring status =
            L"显示 " + std::to_wstring(displayedCount_) + L" / " +
            std::to_wstring(history_.size()) + L" 条";
        SetWindowTextW(filterStatusLabel_, status.c_str());
    }
    InvalidateRect(filterStatusLabel_, nullptr, TRUE);
}

void App::OnSendClicked()
{
    SendCurrentContent(false);
}

bool App::BuildSendPayloadFromControls(std::string& payload,
                                       std::wstring& error)
{
    if (sendEdit_ == nullptr) {
        error = L"发送区尚未初始化。";
        return false;
    }

    const int length = GetWindowTextLengthW(sendEdit_);
    std::wstring input(static_cast<size_t>(length) + 1, L'\0');
    GetWindowTextW(sendEdit_, input.data(), length + 1);
    input.resize(static_cast<size_t>(length));

    const TextEncoding encoding =
        SendMessageW(encodingCombo_, CB_GETCURSEL, 0, 0) == 1
            ? TextEncoding::Gb18030
            : TextEncoding::Utf8;
    const bool hexMode =
        SendMessageW(sendHexCheck_, BM_GETCHECK, 0, 0) == BST_CHECKED;
    const int newlineIndex = std::clamp(
        static_cast<int>(
            SendMessageW(sendNewlineCombo_, CB_GETCURSEL, 0, 0)),
        0, 3);
    return seriallog::BuildSendPayload(
        input, encoding, hexMode,
        static_cast<SendNewline>(newlineIndex), payload, error);
}

bool App::GetSendInterval(int& interval, std::wstring& error)
{
    error.clear();
    int parsed = 0;
    if (sendIntervalCombo_ == nullptr ||
        !ParseInteger(SelectedComboText(sendIntervalCombo_), parsed) ||
        parsed < 10 || parsed > 3600000) {
        error =
            L"定时发送间隔必须是 10 到 3600000 毫秒之间的整数。";
        return false;
    }
    interval = parsed;
    return true;
}

bool App::QueueSend(const std::string& payload, std::wstring& error)
{
    error.clear();
    if (!sessionActive_ || sendEvent_ == nullptr ||
        stopEvent_ == nullptr) {
        error = L"请先打开串口。";
        return false;
    }
    if (payload.empty()) {
        error = L"发送内容为空。";
        return false;
    }

    constexpr size_t kMaxQueuedMessages = 8;
    constexpr size_t kMaxQueuedBytes = 64 * 1024;
    {
        std::lock_guard<std::mutex> lock(sendMutex_);
        if (sendQueue_.size() >= kMaxQueuedMessages ||
            queuedSendBytes_ + payload.size() > kMaxQueuedBytes) {
            error =
                L"发送队列已满：设备可能未就绪或流控阻塞，请稍后再试。";
            return false;
        }
        sendQueue_.push_back(payload);
        queuedSendBytes_ += payload.size();
    }
    SetEvent(sendEvent_);
    return true;
}

bool App::WritePayloadSync(const std::string& payload,
                           std::wstring& error)
{
    error.clear();
    if (port_ == INVALID_HANDLE_VALUE || stopEvent_ == nullptr) {
        error = L"串口已关闭。";
        return false;
    }

    const int baudRate =
        activeConfig_.serial.baudRate > 0
            ? activeConfig_.serial.baudRate
            : 115200;
    const size_t chunkLimit = static_cast<size_t>(
        std::clamp(baudRate / 30, 4, 1024));
    size_t offset = 0;
    while (offset < payload.size()) {
        if (WaitForSingleObject(stopEvent_, 0) == WAIT_OBJECT_0) {
            return false;
        }

        const DWORD chunk = static_cast<DWORD>(
            std::min<size_t>(chunkLimit, payload.size() - offset));
        DWORD written = 0;
        if (!WriteFile(port_, payload.data() + offset, chunk, &written,
                       nullptr)) {
            const DWORD writeError = GetLastError();
            if (WaitForSingleObject(stopEvent_, 0) == WAIT_OBJECT_0) {
                return false;
            }
            if (writeError == ERROR_TIMEOUT ||
                writeError == WAIT_TIMEOUT) {
                error =
                    L"发送超时：设备可能未就绪或流控阻塞。";
            } else {
                error = L"发送失败：" +
                        seriallog::FormatSystemError(writeError);
            }
            return false;
        }

        if (written == 0) {
            error = L"发送超时：设备未接收数据。";
            return false;
        }
        offset += written;
    }
    return true;
}

void App::WriterLoop()
{
    for (;;) {
        HANDLE waitHandles[2] = {stopEvent_, sendEvent_};
        const DWORD waitResult =
            WaitForMultipleObjects(2, waitHandles, FALSE, INFINITE);
        if (waitResult == WAIT_OBJECT_0) {
            return;
        }
        if (waitResult != WAIT_OBJECT_0 + 1) {
            auto* message = new std::wstring(
                L"发送线程等待失败：" +
                seriallog::FormatSystemError(GetLastError()));
            if (!PostMessageW(hwnd_, kMsgError, 0,
                              reinterpret_cast<LPARAM>(message))) {
                delete message;
            }
            return;
        }

        for (;;) {
            if (WaitForSingleObject(stopEvent_, 0) == WAIT_OBJECT_0) {
                return;
            }

            std::string payload;
            {
                std::lock_guard<std::mutex> lock(sendMutex_);
                if (sendQueue_.empty()) {
                    break;
                }
                payload = std::move(sendQueue_.front());
                sendQueue_.pop_front();
                queuedSendBytes_ =
                    queuedSendBytes_ >= payload.size()
                        ? queuedSendBytes_ - payload.size()
                        : 0;
            }

            std::wstring error;
            if (!WritePayloadSync(payload, error)) {
                if (WaitForSingleObject(stopEvent_, 0) == WAIT_OBJECT_0) {
                    return;
                }
                {
                    std::lock_guard<std::mutex> lock(sendMutex_);
                    sendQueue_.clear();
                    queuedSendBytes_ = 0;
                }
                auto* message = new std::wstring(
                    error.empty() ? std::wstring(L"发送失败。") : error);
                if (!PostMessageW(hwnd_, kMsgSendError, 0,
                                  reinterpret_cast<LPARAM>(message))) {
                    delete message;
                }
                continue;
            }

            sentBytes_.fetch_add(payload.size(),
                                 std::memory_order_relaxed);
            PostMessageW(hwnd_, kMsgSent,
                         static_cast<WPARAM>(payload.size()), 0);
        }
    }
}

void App::SendCurrentContent(bool timed)
{
    if (!sessionActive_) {
        if (!timed) {
            ShowError(L"无法发送", L"请先打开串口。");
        }
        return;
    }

    int interval = 0;
    std::wstring error;
    if (timed && !GetSendInterval(interval, error)) {
        StopTimedSend(false);
        ShowError(L"定时发送已停止", error);
        return;
    }

    std::string payload;
    if (!BuildSendPayloadFromControls(payload, error)) {
        if (timed) {
            StopTimedSend(false);
        }
        ShowError(timed ? L"定时发送已停止" : L"无法发送", error);
        return;
    }

    if (!QueueSend(payload, error)) {
        if (timed) {
            StopTimedSend(false);
        }
        ShowError(timed ? L"定时发送已停止" : L"发送失败", error);
        return;
    }

    if (!timed) {
        SetStatus(L"已加入发送队列（" + std::to_wstring(payload.size()) +
                  L" 字节）。");
    }
}

void App::StopTimedSend(bool updateStatus)
{
    if (hwnd_ != nullptr) {
        KillTimer(hwnd_, kSendTimer);
        KillTimer(hwnd_, kSendIntervalTimer);
    }
    if (timedSendCheck_ != nullptr) {
        SendMessageW(timedSendCheck_, BM_SETCHECK, BST_UNCHECKED, 0);
    }
    UpdateSendTimedStatus();
    if (updateStatus && sessionActive_) {
        SetStatus(L"定时发送已关闭。");
    }
}

void App::OnTimedSendToggled()
{
    if (!controlsReady_) {
        return;
    }
    if (SendMessageW(timedSendCheck_, BM_GETCHECK, 0, 0) !=
        BST_CHECKED) {
        StopTimedSend(true);
        return;
    }
    if (!sessionActive_) {
        StopTimedSend(false);
        ShowError(L"无法定时发送", L"请先打开串口。");
        return;
    }

    int interval = 0;
    std::wstring error;
    if (!GetSendInterval(interval, error)) {
        StopTimedSend(false);
        ShowError(L"无法定时发送", error);
        return;
    }

    std::string payload;
    if (!BuildSendPayloadFromControls(payload, error)) {
        StopTimedSend(false);
        ShowError(L"无法定时发送", error);
        return;
    }

    KillTimer(hwnd_, kSendTimer);
    if (SetTimer(hwnd_, kSendTimer, static_cast<UINT>(interval),
                 nullptr) == 0) {
        StopTimedSend(false);
        ShowError(L"无法定时发送",
                  L"无法启动定时器：" +
                      seriallog::FormatSystemError(GetLastError()));
        return;
    }
    UpdateSendTimedStatus();
    SetStatus(L"定时发送已开启，每 " + std::to_wstring(interval) +
              L" ms 发送一次。");
}

void App::OnSendIntervalChanged()
{
    if (!controlsReady_ || !sessionActive_ ||
        SendMessageW(timedSendCheck_, BM_GETCHECK, 0, 0) !=
            BST_CHECKED) {
        return;
    }
    KillTimer(hwnd_, kSendIntervalTimer);
    SetTimer(hwnd_, kSendIntervalTimer, 300, nullptr);
}

void App::ApplySendIntervalChange()
{
    if (!controlsReady_ || !sessionActive_ ||
        SendMessageW(timedSendCheck_, BM_GETCHECK, 0, 0) !=
            BST_CHECKED) {
        return;
    }
    int interval = 0;
    std::wstring error;
    if (!GetSendInterval(interval, error)) {
        return;
    }
    KillTimer(hwnd_, kSendTimer);
    if (SetTimer(hwnd_, kSendTimer, static_cast<UINT>(interval),
                 nullptr) == 0) {
        StopTimedSend(false);
        return;
    }
    UpdateSendTimedStatus();
    SetStatus(L"定时发送间隔已改为 " + std::to_wstring(interval) +
              L" ms。");
}

void App::UpdateSendTimedStatus()
{
    if (sendStatusLabel_ == nullptr) {
        return;
    }
    if (SendMessageW(timedSendCheck_, BM_GETCHECK, 0, 0) !=
        BST_CHECKED) {
        SetWindowTextW(sendStatusLabel_, L"定时发送：关闭");
        return;
    }

    int interval = 0;
    std::wstring error;
    if (GetSendInterval(interval, error)) {
        const std::wstring text =
            L"定时发送：每 " + std::to_wstring(interval) + L" ms";
        SetWindowTextW(sendStatusLabel_, text.c_str());
    } else {
        SetWindowTextW(sendStatusLabel_, L"定时发送：间隔无效");
    }
}

void App::ClearDisplay()
{
    history_.clear();
    historyCharacters_ = 0;
    displayedCount_ = 0;
    if (logEdit_ != nullptr) {
        SetWindowTextW(logEdit_, L"");
    }
    UpdateFilterStatus();
}

void App::UpdateFooter()
{
    if (footerLabel_ == nullptr) {
        return;
    }

    const std::wstring logName =
        lastLogPath_.empty()
            ? L"尚未生成"
            : fs::path(lastLogPath_).filename().wstring();
    std::wstring rawSuffix;
    if (!lastRawPath_.empty()) {
        rawSuffix =
            L" + " + fs::path(lastRawPath_).filename().wstring();
    }

    const std::wstring text =
        L"日志：" + logName + rawSuffix + L"    接收：" +
        FormatByteCount(receivedBytes_.load(std::memory_order_relaxed)) +
        L" | 记录 " +
        std::to_wstring(entryCount_.load(std::memory_order_relaxed)) +
        L" 行 | 发送：" +
        FormatByteCount(sentBytes_.load(std::memory_order_relaxed));
    SetWindowTextW(footerLabel_, text.c_str());

    footerTooltip_ =
        L"日志文件：" +
        (lastLogPath_.empty() ? std::wstring(L"（尚未生成）") : lastLogPath_);
    if (!lastRawPath_.empty()) {
        footerTooltip_ += L"\n原始数据：" + lastRawPath_;
    }
    footerTooltip_ += L"\n已发送：" +
                      FormatByteCount(
                          sentBytes_.load(std::memory_order_relaxed));
    UpdateFooterTooltip();
}

void App::UpdateFooterTooltip()
{
    if (tooltip_ == nullptr || hwnd_ == nullptr || footerLabel_ == nullptr) {
        return;
    }
    TOOLINFOW toolInfo{};
    toolInfo.cbSize = sizeof(toolInfo);
    toolInfo.hwnd = hwnd_;
    toolInfo.uId = reinterpret_cast<UINT_PTR>(footerLabel_);
    toolInfo.lpszText = const_cast<LPWSTR>(footerTooltip_.c_str());
    SendMessageW(tooltip_, TTM_UPDATETIPTEXTW, 0,
                 reinterpret_cast<LPARAM>(&toolInfo));
}

void App::SetStatus(const std::wstring& text)
{
    if (statusLabel_ != nullptr) {
        SetWindowTextW(statusLabel_, text.c_str());
    }
}

void App::ShowError(const std::wstring& title,
                    const std::wstring& message)
{
    MessageBoxW(hwnd_, message.c_str(), title.c_str(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
}

void App::BrowseForDirectory()
{
    std::wstring chosen;
    if (PickFolder(hwnd_, exportDir_, chosen)) {
        exportDir_ = chosen;
        SetWindowTextW(dirEdit_, exportDir_.c_str());
        SaveSettings();
    }
}

void App::ResetDefaultDirectory()
{
    exportDir_ = defaultExportDir_;
    SetWindowTextW(dirEdit_, exportDir_.c_str());
    SaveSettings();
}

void App::OpenLogDirectory()
{
    std::error_code error;
    fs::create_directories(exportDir_, error);

    if (!lastLogPath_.empty() &&
        fs::exists(fs::path(lastLogPath_), error)) {
        const std::wstring arguments =
            L"/select,\"" + lastLogPath_ + L"\"";
        ShellExecuteW(hwnd_, L"open", L"explorer.exe",
                      arguments.c_str(), nullptr, SW_SHOWNORMAL);
        return;
    }

    const HINSTANCE result = ShellExecuteW(
        hwnd_, L"open", exportDir_.c_str(), nullptr, nullptr,
        SW_SHOWNORMAL);
    if (reinterpret_cast<INT_PTR>(result) <= 32) {
        ShowError(L"无法打开目录",
                  L"无法打开导出目录：\n" + exportDir_);
    }
}

}  // namespace

int WINAPI wWinMain(HINSTANCE instance,
                    HINSTANCE,
                    PWSTR,
                    int showCommand)
{
    App app;
    return app.Run(instance, showCommand);
}
