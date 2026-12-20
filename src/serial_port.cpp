#include "serial_port.h"

#include "logger_core.h"

#include <initguid.h>
#include <devguid.h>
#include <setupapi.h>

#include <algorithm>
#include <cwctype>
#include <iterator>
#include <map>

namespace seriallog {
namespace {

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

std::wstring DescribePort(int comNumber, const std::wstring& description)
{
    std::wstring result = L"COM" + std::to_wstring(comNumber);
    if (!description.empty()) {
        result += L" — " + description;
    }
    return result;
}

void AddOrUpdatePort(std::map<int, std::wstring>& ports,
                     const std::wstring& text,
                     bool replaceExisting)
{
    int comNumber = 0;
    if (!ParseComNumber(text, comNumber)) {
        return;
    }

    const std::wstring cleaned = CleanPortDescription(text);
    auto found = ports.find(comNumber);
    if (found == ports.end()) {
        ports.emplace(comNumber, cleaned);
    } else if (replaceExisting && !cleaned.empty()) {
        found->second = cleaned;
    }
}

void EnumerateFromRegistry(std::map<int, std::wstring>& ports)
{
    HKEY key = nullptr;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE,
                      L"HARDWARE\\DEVICEMAP\\SERIALCOMM", 0, KEY_READ,
                      &key) != ERROR_SUCCESS) {
        return;
    }

    for (DWORD index = 0;; ++index) {
        wchar_t valueName[512]{};
        DWORD valueNameLength = 512;
        wchar_t data[256]{};
        DWORD dataSize = sizeof(data) - sizeof(wchar_t);
        DWORD type = 0;

        const LONG result =
            RegEnumValueW(key, index, valueName, &valueNameLength, nullptr,
                          &type, reinterpret_cast<BYTE*>(data), &dataSize);
        if (result == ERROR_NO_MORE_ITEMS) {
            break;
        }
        if (result != ERROR_SUCCESS) {
            continue;
        }
        if (type != REG_SZ && type != REG_EXPAND_SZ) {
            continue;
        }

        data[std::min<DWORD>(dataSize / sizeof(wchar_t), 255)] = L'\0';
        int comNumber = 0;
        if (!ParseComNumber(data, comNumber)) {
            continue;
        }

        if (ports.find(comNumber) == ports.end()) {
            ports.emplace(comNumber, TrimWhitespace(valueName));
        }
    }

    RegCloseKey(key);
}

void EnumerateFromSetupApi(std::map<int, std::wstring>& ports)
{
    HDEVINFO devices = SetupDiGetClassDevsW(
        &GUID_DEVCLASS_PORTS, nullptr, nullptr, DIGCF_PRESENT);
    if (devices == INVALID_HANDLE_VALUE) {
        return;
    }

    for (DWORD index = 0;; ++index) {
        SP_DEVINFO_DATA device{};
        device.cbSize = sizeof(device);
        if (!SetupDiEnumDeviceInfo(devices, index, &device)) {
            break;
        }

        wchar_t property[1024]{};
        DWORD propertyType = 0;
        DWORD required = 0;
        bool found = SetupDiGetDeviceRegistryPropertyW(
                         devices, &device, SPDRP_FRIENDLYNAME, &propertyType,
                         reinterpret_cast<PBYTE>(property), sizeof(property),
                         &required) != FALSE;
        if (!found) {
            found = SetupDiGetDeviceRegistryPropertyW(
                        devices, &device, SPDRP_DEVICEDESC, &propertyType,
                        reinterpret_cast<PBYTE>(property), sizeof(property),
                        &required) != FALSE;
        }
        if (!found) {
            continue;
        }

        AddOrUpdatePort(ports, property, true);
    }

    SetupDiDestroyDeviceInfoList(devices);
}

std::wstring OpenErrorMessage(int comNumber, DWORD errorCode)
{
    std::wstring message = L"无法打开 COM" + std::to_wstring(comNumber) + L"：" +
                           FormatSystemError(errorCode);
    if (errorCode == ERROR_ACCESS_DENIED) {
        message += L"\n端口可能正被其他串口工具占用，或当前用户没有访问权限。";
    } else if (errorCode == ERROR_FILE_NOT_FOUND ||
               errorCode == ERROR_PATH_NOT_FOUND) {
        message += L"\n端口已不存在，请点击“刷新”后重试。";
    }
    return message;
}

bool ConfigureSerialPort(HANDLE port,
                         const SerialConfig& config,
                         DWORD& errorCode)
{
    DCB dcb{};
    dcb.DCBlength = sizeof(dcb);
    if (!GetCommState(port, &dcb)) {
        errorCode = GetLastError();
        return false;
    }

    static constexpr BYTE kParity[] = {
        NOPARITY, ODDPARITY, EVENPARITY, MARKPARITY, SPACEPARITY};
    static constexpr BYTE kStopBits[] = {
        ONESTOPBIT, ONE5STOPBITS, TWOSTOPBITS};

    const int parityIndex =
        std::clamp(config.parity, 0, static_cast<int>(std::size(kParity) - 1));
    const int stopIndex =
        std::clamp(config.stopBits, 0, static_cast<int>(std::size(kStopBits) - 1));

    dcb.BaudRate = static_cast<DWORD>(config.baudRate);
    dcb.ByteSize = static_cast<BYTE>(std::clamp(config.dataBits, 5, 8));
    dcb.Parity = kParity[parityIndex];
    dcb.StopBits = kStopBits[stopIndex];

    dcb.fBinary = TRUE;
    dcb.fParity = parityIndex != 0;
    dcb.fOutxCtsFlow = config.flow == 1;
    dcb.fOutxDsrFlow = FALSE;
    dcb.fDtrControl = DTR_CONTROL_ENABLE;
    dcb.fDsrSensitivity = FALSE;
    dcb.fTXContinueOnXoff = TRUE;
    dcb.fOutX = config.flow == 2;
    dcb.fInX = config.flow == 2;
    dcb.fErrorChar = FALSE;
    dcb.fNull = FALSE;
    dcb.fRtsControl =
        config.flow == 1 ? RTS_CONTROL_HANDSHAKE : RTS_CONTROL_ENABLE;
    dcb.fAbortOnError = FALSE;

    if (!SetCommState(port, &dcb)) {
        errorCode = GetLastError();
        return false;
    }

    SetupComm(port, 64 * 1024, 4096);

    COMMTIMEOUTS timeouts{};
    timeouts.ReadIntervalTimeout = MAXDWORD;
    timeouts.ReadTotalTimeoutMultiplier = MAXDWORD;
    timeouts.ReadTotalTimeoutConstant = 100;
    timeouts.WriteTotalTimeoutMultiplier = 0;
    timeouts.WriteTotalTimeoutConstant = 800;
    if (!SetCommTimeouts(port, &timeouts)) {
        errorCode = GetLastError();
        return false;
    }

    return true;
}

}  // namespace

bool ParseComNumber(const std::wstring& text, int& comNumber)
{
    for (size_t index = 0; index + 3 < text.size(); ++index) {
        if (std::towupper(text[index]) != L'C' ||
            std::towupper(text[index + 1]) != L'O' ||
            std::towupper(text[index + 2]) != L'M') {
            continue;
        }

        size_t cursor = index + 3;
        if (cursor >= text.size() || !std::iswdigit(text[cursor])) {
            continue;
        }

        int value = 0;
        while (cursor < text.size() && std::iswdigit(text[cursor])) {
            value = value * 10 + (text[cursor] - L'0');
            if (value > 256) {
                break;
            }
            ++cursor;
        }

        if (value >= 1 && value <= 256) {
            comNumber = value;
            return true;
        }
    }
    return false;
}

std::wstring CleanPortDescription(const std::wstring& description)
{
    std::wstring cleaned = TrimWhitespace(description);
    if (cleaned.size() >= 3 && cleaned.back() == L')') {
        const size_t open = cleaned.rfind(L'(');
        if (open != std::wstring::npos) {
            int ignored = 0;
            if (ParseComNumber(cleaned.substr(open + 1,
                                              cleaned.size() - open - 2),
                               ignored)) {
                cleaned = TrimWhitespace(cleaned.substr(0, open));
            }
        }
    }
    return cleaned;
}

std::vector<SerialPortInfo> EnumerateSerialPorts()
{
    std::map<int, std::wstring> ports;
    EnumerateFromRegistry(ports);
    EnumerateFromSetupApi(ports);

    std::vector<SerialPortInfo> result;
    result.reserve(ports.size());
    for (const auto& entry : ports) {
        SerialPortInfo info;
        info.comNumber = entry.first;
        info.deviceName = entry.second;
        info.description = CleanPortDescription(entry.second);
        info.displayName = DescribePort(info.comNumber, info.description);
        result.push_back(std::move(info));
    }
    return result;
}

bool OpenSerialPort(const SerialConfig& config,
                    HANDLE& port,
                    std::wstring& error)
{
    port = INVALID_HANDLE_VALUE;
    error.clear();

    if (config.comNumber < 1 || config.comNumber > 256) {
        error = L"无效的串口编号。";
        return false;
    }
    if (config.baudRate < 1 || config.baudRate > 4000000) {
        error = L"波特率必须在 1 到 4000000 之间。";
        return false;
    }

    const std::wstring path =
        L"\\\\.\\COM" + std::to_wstring(config.comNumber);
    HANDLE handle = CreateFileW(
        path.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL, nullptr);
    if (handle == INVALID_HANDLE_VALUE) {
        error = OpenErrorMessage(config.comNumber, GetLastError());
        return false;
    }

    DWORD errorCode = 0;
    if (!ConfigureSerialPort(handle, config, errorCode)) {
        CloseHandle(handle);
        error = L"无法配置 COM" + std::to_wstring(config.comNumber) + L"：" +
                FormatSystemError(errorCode);
        return false;
    }

    port = handle;
    return true;
}

}  // namespace seriallog
