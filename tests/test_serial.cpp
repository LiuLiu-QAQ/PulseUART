#include "../src/serial_port.h"

#include <iostream>
#include <string>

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

void TestComParsing()
{
    int number = 0;
    CHECK(seriallog::ParseComNumber(L"USB-SERIAL CH340 (COM12)", number));
    CHECK(number == 12);
    CHECK(seriallog::ParseComNumber(
        L"Standard Serial over Bluetooth link (com7)", number));
    CHECK(number == 7);
    CHECK(!seriallog::ParseComNumber(L"COM0", number));
    CHECK(!seriallog::ParseComNumber(L"COM257", number));
    CHECK(!seriallog::ParseComNumber(L"Communication port", number));

    CHECK(seriallog::CleanPortDescription(L"USB-SERIAL CH340 (COM5)") ==
          L"USB-SERIAL CH340");
    CHECK(seriallog::CleanPortDescription(
              L"Standard Serial over Bluetooth link (COM4)") ==
          L"Standard Serial over Bluetooth link");
    CHECK(seriallog::CleanPortDescription(L"  Custom Port  ") ==
          L"Custom Port");
}

void TestEnumerationShape()
{
    const auto ports = seriallog::EnumerateSerialPorts();
    for (const auto& port : ports) {
        CHECK(port.comNumber >= 1 && port.comNumber <= 256);
        CHECK(port.displayName.rfind(L"COM", 0) == 0);
    }
}

void TestMissingPortError()
{
    seriallog::SerialConfig config;
    config.comNumber = 255;
    config.baudRate = 115200;

    HANDLE port = INVALID_HANDLE_VALUE;
    std::wstring error;
    CHECK(!seriallog::OpenSerialPort(config, port, error));
    CHECK(port == INVALID_HANDLE_VALUE);
    CHECK(error.find(L"COM255") != std::wstring::npos);
}

}  // namespace

int main()
{
    TestComParsing();
    TestEnumerationShape();
    TestMissingPortError();

    if (failures != 0) {
        std::cerr << failures << " test(s) failed.\n";
        return 1;
    }
    std::cout << "All serial_port tests passed.\n";
    return 0;
}
