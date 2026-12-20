// Windows SDK helpers. The executable name selects the same protocol as the macOS helpers.
#define NOMINMAX
#include <windows.h>
#include <gdiplus.h>
#include <shlwapi.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Data.Json.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.Media.Ocr.h>
#include <winrt/Windows.Storage.Streams.h>
#include <winrt/Windows.Storage.h>
#include <iostream>
#include <fstream>
#include <io.h>
#include <fcntl.h>
#include <filesystem>
using namespace winrt;
using namespace Windows::Data::Json;
using namespace Windows::Storage::Streams;
namespace fs = std::filesystem;

static std::string read_input() {
    return {std::istreambuf_iterator<char>(std::cin),{}};
}
static int recognize(int argc, wchar_t** argv) {
    using namespace Windows::Graphics::Imaging;
    using namespace Windows::Media::Ocr;
    IRandomAccessStream stream{nullptr};
    if (argc==2) {
        stream=Windows::Storage::StorageFile::GetFileFromPathAsync(argv[1]).get().OpenReadAsync().get();
    } else {
        auto bytes=read_input();
        if(bytes.empty() || bytes.size()>512*1024*1024) return 2;
        stream=InMemoryRandomAccessStream();
        DataWriter writer(stream);
        writer.WriteBytes({reinterpret_cast<uint8_t*>(bytes.data()),uint32_t(bytes.size())});
        writer.StoreAsync().get();
        writer.DetachStream();
        stream.Seek(0);
    }
    auto decoder=BitmapDecoder::CreateAsync(stream).get();
    auto engine=OcrEngine::TryCreateFromUserProfileLanguages();
    if(!engine) return 3;
    BitmapTransform xf;
    double scale=std::min(1.,double(OcrEngine::MaxImageDimension())/std::max(decoder.PixelWidth(),decoder.PixelHeight()));
    xf.ScaledWidth(std::max(1u,uint32_t(scale*decoder.PixelWidth())));
    xf.ScaledHeight(std::max(1u,uint32_t(scale*decoder.PixelHeight())));
    auto bitmap=decoder.GetSoftwareBitmapAsync(BitmapPixelFormat::Bgra8,BitmapAlphaMode::Ignore,xf,ExifOrientationMode::IgnoreExifOrientation,ColorManagementMode::DoNotColorManage).get();
    auto result=engine.RecognizeAsync(bitmap).get();
    JsonArray lines;
    for(auto const& line:result.Lines()) {
        if(!line.Words().Size()) continue;
        float w=float(bitmap.PixelWidth()),h=float(bitmap.PixelHeight()),x=w,y=h,right=0,bottom=0;
        JsonArray words;
        for(auto const& word:line.Words()) {
            auto b=word.BoundingRect();
            x=std::min(x,b.X);y=std::min(y,b.Y);
            right=std::max(right,b.X+b.Width);bottom=std::max(bottom,b.Y+b.Height);
            words.Append(JsonValue::CreateStringValue(word.Text()));
        }
        JsonObject obj;
        obj.SetNamedValue(L"text",JsonValue::CreateStringValue(line.Text()));
        obj.SetNamedValue(L"words",words);
        auto put=[&](auto k,double v){obj.SetNamedValue(k,JsonValue::CreateNumberValue(v));};
        put(L"x",x/w);put(L"y",bottom/h);put(L"width",(right-x)/w);put(L"height",(bottom-y)/h);
        // Windows OCR supplies no per-line confidence. Use the default inclusion weight.
        put(L"confidence",1);
        lines.Append(obj);
    }
    std::cout<<to_string(lines.Stringify());
    return 0;
}
#include "proof_win.hpp"
#include "thumbnail_win.hpp"
#include "audio_win.hpp"
int wmain(int argc,wchar_t**argv) try {
    _setmode(_fileno(stdin),_O_BINARY);
    _setmode(_fileno(stdout),_O_BINARY);

    auto name=fs::path(argv[0]).stem();
    if(name==L"proof" && argc==3) {
        Gdiplus::GdiplusStartupInput in;
        ULONG_PTR token;
        if(Gdiplus::GdiplusStartup(&token,&in,nullptr)!=Gdiplus::Ok)return 2;
        check_hresult(OleInitialize(nullptr));
        auto status=wcscmp(argv[1],L"--drag")==0 ? show_thumbnail(argv[2]) : stamp_image(_wtoi(argv[1]),_wtoi(argv[2]));
        OleUninitialize();
        Gdiplus::GdiplusShutdown(token);
        return status;
    }
    init_apartment();
    if(name==L"ambience")return ambience();
    if(name==L"player")return audio_player();
    if(name==L"recognize") return recognize(argc,argv);
    return 1;
} catch(...) {return 2;}
