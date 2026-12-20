#pragma once

#ifndef NOMINMAX
#define NOMINMAX
#endif

#include <windows.h>

#include <string>
#include <vector>

namespace seriallog {

struct SerialPortInfo {
    int comNumber = 0;
    std::wstring deviceName;
    std::wstring description;
    std::wstring displayName;
};

struct SerialConfig {
    int comNumber = 0;
    int baudRate = 115200;
    int dataBits = 8;
    int parity = 0;    // 0=None, 1=Odd, 2=Even, 3=Mark, 4=Space
    int stopBits = 0;  // 0=1, 1=1.5, 2=2
    int flow = 0;      // 0=None, 1=RTS/CTS, 2=XON/XOFF
    std::wstring portLabel;
};

bool ParseComNumber(const std::wstring& text, int& comNumber);
std::wstring CleanPortDescription(const std::wstring& description);
std::vector<SerialPortInfo> EnumerateSerialPorts();

bool OpenSerialPort(const SerialConfig& config,
                    HANDLE& port,
                    std::wstring& error);

}  // namespace seriallog
