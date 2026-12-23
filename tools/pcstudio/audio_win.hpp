#include <winrt/Windows.Media.Playback.h>
#include <winrt/Windows.Media.Core.h>
#include <winrt/Windows.Media.h>
#include <winrt/Windows.Foundation.h>
#include <random>
#include <sstream>
#include <thread>
#include <atomic>

static int audio_player(){
    using namespace Windows::Media::Playback;
    using Windows::Media::Core::MediaSource;
    MediaPlayer player;
    player.MediaEnded([](auto&&,auto&&){std::cout<<"end"<<std::endl;});
    player.MediaFailed([](auto&&,auto&&){std::cout<<"error"<<std::endl;});
    auto session=player.PlaybackSession();
    session.PositionChanged([](auto const& s,auto&&){
        std::cout<<"time "<<s.Position().count()/1e7<<" "<<s.NaturalDuration().count()/1e7<<std::endl;
    });
    for(std::string line;std::getline(std::cin,line);){
        auto o=JsonObject::Parse(to_hstring(line));
        if(o.GetNamedBoolean(L"radio",false)){std::cout<<"unavailable"<<std::endl;return 0;}
        if(o.HasKey(L"gain"))player.Volume(std::clamp(o.GetNamedNumber(L"gain"),0.,1.));
        if(o.HasKey(L"file")){
            auto file=o.GetNamedString(L"file");
            if(fs::path(file.c_str()).is_absolute()){
                player.Source(MediaSource::CreateFromStorageFile(Windows::Storage::StorageFile::GetFileFromPathAsync(file).get()));
            }else{
                Windows::Foundation::Uri uri(file);
                if(uri.SchemeName()!=L"https")return 2;
                player.Source(MediaSource::CreateFromUri(uri));
            }
        }
        if(o.HasKey(L"seek"))session.Position(Windows::Foundation::TimeSpan{int64_t(o.GetNamedNumber(L"seek")*1e7)});
        if(o.HasKey(L"play")){if(o.GetNamedBoolean(L"play"))player.Play();else player.Pause();}
    }
    player.Close();
    return 0;
}
