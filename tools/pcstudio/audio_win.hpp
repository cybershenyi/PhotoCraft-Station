#include <winrt/Windows.Media.Playback.h>
#include <winrt/Windows.Media.Core.h>
#include <winrt/Windows.Media.h>
#include <winrt/Windows.Foundation.h>
#include <random>
#include <sstream>
#include <thread>
#include <atomic>

static int ambience() {
    std::atomic<float> gain[3]{};
    std::jthread sound([&](std::stop_token stop){
        WAVEFORMATEX fmt{WAVE_FORMAT_PCM,1,44100,88200,2,16,0};
        HWAVEOUT out{};
        if(waveOutOpen(&out,WAVE_MAPPER,&fmt,0,0,CALLBACK_NULL)!=MMSYSERR_NOERROR)return;
        short samples[4][2048]{};
        WAVEHDR frames[4]{};
        std::mt19937 rng(std::random_device{}());
        std::uniform_real_distribution<float> rand(-1.f,1.f);
        float a=0,b=0;
        for(int i=0;i<4;++i) {
            frames[i].lpData=(char*)samples[i];
            frames[i].dwBufferLength=sizeof(samples[i]);
            waveOutPrepareHeader(out,&frames[i],sizeof(WAVEHDR));
        }
        while(!stop.stop_requested()){
            for(int i=0;i<4;++i)if(!(frames[i].dwFlags&WHDR_INQUEUE)){
                for(auto& v:samples[i]){
                    float x=rand(rng);a=.95f*a+.05f*x;b=.993f*b+.007f*rand(rng);
                    v=short(6800*std::clamp(x*gain[0]+a*4*gain[1]+b*12*gain[2],-1.f,1.f));
                }
                waveOutWrite(out,&frames[i],sizeof(WAVEHDR));
            }
            Sleep(10);
        }
        waveOutReset(out);
        for(auto& f:frames)waveOutUnprepareHeader(out,&f,sizeof(f));
        waveOutClose(out);
    });
    float v;
    while(std::cin>>v) {
        gain[0]=v;
        for(int i=1;i<3;++i)if(std::cin>>v)gain[i]=v;
    }
    return 0;
}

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
