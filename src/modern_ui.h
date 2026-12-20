#pragma once

#ifndef NOMINMAX
#define NOMINMAX
#endif

#include <windows.h>
#include <gdiplus.h>

#include <algorithm>
#include <cmath>
#include <deque>
#include <string>
#include <vector>

namespace ui {

using Gdiplus::Bitmap;
using Gdiplus::Color;
using Gdiplus::Font;
using Gdiplus::FontFamily;
using Gdiplus::FontStyle;
using Gdiplus::FontStyleBold;
using Gdiplus::FontStyleRegular;
using Gdiplus::Graphics;
using Gdiplus::GraphicsPath;
using Gdiplus::LinearGradientBrush;
using Gdiplus::Pen;
using Gdiplus::PointF;
using Gdiplus::RectF;
using Gdiplus::SolidBrush;
using Gdiplus::StringAlignment;
using Gdiplus::StringAlignmentCenter;
using Gdiplus::StringAlignmentFar;
using Gdiplus::StringAlignmentNear;
using Gdiplus::StringFormat;
using Gdiplus::StringFormatFlags;
using Gdiplus::StringFormatFlagsNoWrap;
using Gdiplus::StringTrimming;
using Gdiplus::StringTrimmingEllipsisCharacter;
using Gdiplus::StringTrimmingNone;
using Gdiplus::UnitPixel;

struct Theme {
    Color pageBg;
    Color cardBg;
    Color cardBgAlt;
    Color controlBg;
    Color ink;
    Color ink2;
    Color ink3;
    Color stroke;
    Color strokeStrong;
    Color accent;
    Color onAccent;
    Color danger;
    Color hover;
    Color cyan;
    Color purple;
    Color amber;
    Color green;
    Color pink;

    static Theme Light()
    {
        return Theme{
            Color(255, 243, 243, 243),
            Color(255, 250, 250, 250),
            Color(255, 255, 255, 255),
            Color(255, 255, 255, 255),
            Color(255, 27, 28, 34),
            Color(255, 91, 95, 109),
            Color(255, 142, 146, 160),
            Color(255, 226, 227, 231),
            Color(255, 211, 213, 219),
            Color(255, 0, 103, 192),
            Color(255, 255, 255, 255),
            Color(255, 196, 43, 28),
            Color(255, 235, 237, 241),
            Color(255, 10, 139, 189),
            Color(255, 106, 82, 236),
            Color(255, 194, 122, 0),
            Color(255, 31, 157, 85),
            Color(255, 214, 51, 108),
        };
    }

    static Theme Dark()
    {
        return Theme{
            Color(255, 32, 32, 32),
            Color(255, 39, 40, 43),
            Color(255, 44, 45, 48),
            Color(255, 49, 50, 54),
            Color(255, 241, 242, 246),
            Color(255, 169, 173, 187),
            Color(255, 111, 115, 132),
            Color(255, 57, 58, 62),
            Color(255, 73, 74, 79),
            Color(255, 76, 194, 255),
            Color(255, 0, 33, 59),
            Color(255, 255, 106, 92),
            Color(255, 52, 53, 58),
            Color(255, 70, 207, 244),
            Color(255, 155, 140, 255),
            Color(255, 244, 180, 70),
            Color(255, 79, 209, 139),
            Color(255, 255, 122, 168),
        };
    }
};

inline Color WithAlpha(const Color& color, BYTE alpha)
{
    return Color(alpha, color.GetR(), color.GetG(), color.GetB());
}

inline GraphicsPath RoundRectPath(const RectF& rect, float radius)
{
    GraphicsPath path;
    const float maxRadius = std::min(rect.Width, rect.Height) * 0.5f;
    const float r = std::max(0.0f, std::min(radius, maxRadius));
    if (r <= 0.01f) {
        path.AddRectangle(rect);
        return path;
    }
    const float d = r * 2.0f;
    path.AddArc(rect.X, rect.Y, d, d, 180.0f, 90.0f);
    path.AddArc(rect.X + rect.Width - d, rect.Y, d, d, 270.0f, 90.0f);
    path.AddArc(rect.X + rect.Width - d,
                rect.Y + rect.Height - d, d, d, 0.0f, 90.0f);
    path.AddArc(rect.X, rect.Y + rect.Height - d, d, d, 90.0f, 90.0f);
    path.CloseFigure();
    return path;
}

inline void FillRoundRect(Graphics& graphics,
                          const RectF& rect,
                          float radius,
                          const Color& color)
{
    GraphicsPath path = RoundRectPath(rect, radius);
    SolidBrush brush(color);
    graphics.FillPath(&brush, &path);
}

inline void DrawRoundRect(Graphics& graphics,
                          const RectF& rect,
                          float radius,
                          const Color& color,
                          float width = 1.0f)
{
    GraphicsPath path = RoundRectPath(rect, radius);
    Pen pen(color, width);
    graphics.DrawPath(&pen, &path);
}

inline void DrawText(Graphics& graphics,
                     const std::wstring& text,
                     const RectF& rect,
                     float pixelSize,
                     const Color& color,
                     FontStyle style = FontStyleRegular,
                     StringAlignment horizontal = StringAlignmentNear,
                     StringAlignment vertical = StringAlignmentNear,
                     const wchar_t* familyName = L"Microsoft YaHei UI",
                     bool wrap = false,
                     bool ellipsis = false)
{
    FontFamily family(familyName);
    Font font(&family, pixelSize, style, UnitPixel);
    SolidBrush brush(color);
    StringFormat format;
    format.SetAlignment(horizontal);
    format.SetLineAlignment(vertical);
    format.SetTrimming(ellipsis ? StringTrimmingEllipsisCharacter
                                : StringTrimmingNone);
    if (!wrap) {
        format.SetFormatFlags(StringFormatFlagsNoWrap);
    }
    graphics.DrawString(text.c_str(), static_cast<INT>(text.size()), &font,
                        rect, &format, &brush);
}

inline void DrawGlyph(Graphics& graphics,
                      wchar_t glyph,
                      const RectF& rect,
                      float pixelSize,
                      const Color& color)
{
    const std::wstring text(1, glyph);
    DrawText(graphics, text, rect, pixelSize, color, FontStyleRegular,
             StringAlignmentCenter, StringAlignmentCenter,
             L"Segoe MDL2 Assets", false, false);
}

inline void DrawSparkline(Graphics& graphics,
                          const RectF& rect,
                          const std::deque<double>& values,
                          const Color& color)
{
    if (rect.Width < 8.0f || rect.Height < 8.0f) {
        return;
    }

    Pen grid(WithAlpha(color, 36), 1.0f);
    graphics.DrawLine(&grid, rect.X, rect.Y + rect.Height * 0.55f,
                      rect.X + rect.Width, rect.Y + rect.Height * 0.55f);

    if (values.empty()) {
        SolidBrush dot(WithAlpha(color, 150));
        graphics.FillEllipse(&dot, rect.X + rect.Width - 3.0f,
                             rect.Y + rect.Height * 0.55f - 2.0f, 4.0f,
                             4.0f);
        return;
    }

    double maximum = 1.0;
    for (double value : values) {
        maximum = std::max(maximum, value);
    }

    const size_t count = std::max<size_t>(2, values.size());
    std::vector<PointF> points;
    points.reserve(count);
    for (size_t index = 0; index < count; ++index) {
        const size_t source =
            values.size() == 1
                ? 0
                : std::min(values.size() - 1,
                           index * (values.size() - 1) / (count - 1));
        const double normalized =
            std::max(0.0, std::min(1.0, values[source] / maximum));
        const float x =
            rect.X + rect.Width * static_cast<float>(index) /
                         static_cast<float>(count - 1);
        const float y =
            rect.Y + rect.Height - 2.0f -
            static_cast<float>(normalized) * (rect.Height - 6.0f);
        points.emplace_back(x, y);
    }

    GraphicsPath linePath;
    linePath.AddLines(points.data(), static_cast<INT>(points.size()));
    GraphicsPath fillPath = linePath;
    fillPath.AddLine(points.back().X, points.back().Y,
                     points.back().X, rect.Y + rect.Height);
    fillPath.AddLine(points.back().X, rect.Y + rect.Height, points.front().X,
                     rect.Y + rect.Height);
    fillPath.CloseFigure();

    LinearGradientBrush fill(
        PointF(rect.X, rect.Y), PointF(rect.X, rect.Y + rect.Height),
        WithAlpha(color, 62), WithAlpha(color, 0));
    graphics.FillPath(&fill, &fillPath);

    Pen pen(color, 1.8f);
    pen.SetLineJoin(Gdiplus::LineJoinRound);
    graphics.DrawPath(&pen, &linePath);

    SolidBrush dot(color);
    const PointF last = points.back();
    graphics.FillEllipse(&dot, last.X - 2.5f, last.Y - 2.5f, 5.0f, 5.0f);
}

inline void DrawAppLogo(Graphics& graphics, const RectF& rect)
{
    FillRoundRect(graphics, rect, rect.Width * 0.24f,
                  Color(255, 10, 31, 48));
    DrawRoundRect(graphics, rect, rect.Width * 0.24f,
                  Color(255, 45, 171, 195), 1.2f);

    const float x = rect.X;
    const float y = rect.Y;
    const float w = rect.Width;
    const float h = rect.Height;
    PointF points[] = {
        PointF(x + w * 0.16f, y + h * 0.56f),
        PointF(x + w * 0.33f, y + h * 0.56f),
        PointF(x + w * 0.42f, y + h * 0.33f),
        PointF(x + w * 0.52f, y + h * 0.72f),
        PointF(x + w * 0.62f, y + h * 0.41f),
        PointF(x + w * 0.71f, y + h * 0.56f),
        PointF(x + w * 0.85f, y + h * 0.56f),
    };
    Pen pen(Color(255, 82, 227, 194), std::max(1.6f, w * 0.075f));
    pen.SetLineJoin(Gdiplus::LineJoinRound);
    pen.SetStartCap(Gdiplus::LineCapRound);
    pen.SetEndCap(Gdiplus::LineCapRound);
    graphics.DrawLines(&pen, points, static_cast<INT>(std::size(points)));
}

inline std::wstring FormatRate(double bytesPerSecond)
{
    wchar_t buffer[64]{};
    if (bytesPerSecond < 1024.0) {
        std::swprintf(buffer, 64, L"%.0f B/s", std::max(0.0, bytesPerSecond));
    } else if (bytesPerSecond < 1024.0 * 1024.0) {
        std::swprintf(buffer, 64, L"%.1f KB/s", bytesPerSecond / 1024.0);
    } else {
        std::swprintf(buffer, 64, L"%.2f MB/s",
                      bytesPerSecond / (1024.0 * 1024.0));
    }
    return buffer;
}

}  // namespace ui
