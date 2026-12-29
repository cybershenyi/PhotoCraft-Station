#include <shlobj.h>
#include <vector>
// A no-activate thumbnail keeps the receiving application in the foreground.
static Gdiplus::Image* thumbnail;
static std::vector<fs::path> drag_paths;
static LRESULT CALLBACK thumbnail_proc(HWND window,UINT msg,WPARAM wp,LPARAM lp) {
    switch(msg){
    case WM_MOUSEACTIVATE:return MA_NOACTIVATE;
    case WM_MOUSEMOVE:
        if (!GetWindowLongPtrW(window, GWLP_USERDATA)) {
            TRACKMOUSEEVENT track{sizeof(TRACKMOUSEEVENT), TME_LEAVE, window, 0};
            if (TrackMouseEvent(&track)) {
                SetWindowLongPtrW(window, GWLP_USERDATA, 1);
                KillTimer(window, 1);
                InvalidateRect(window, nullptr, FALSE);
            }
        }
        return 0;
    case WM_MOUSELEAVE:
        SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        SetTimer(window, 1, 9000, nullptr);
        InvalidateRect(window, nullptr, FALSE);
        return 0;
    case WM_TIMER:
        if (GetWindowLongPtrW(window, GWLP_USERDATA)) return 0;
        [[fallthrough]];
    case WM_RBUTTONUP:DestroyWindow(window);return 0;
    case WM_DESTROY:PostQuitMessage(0);return 0;
    case WM_PAINT:{
        PAINTSTRUCT ps;HDC dc=BeginPaint(window,&ps);
        {
            Gdiplus::Graphics graphics(dc);
            graphics.Clear(Gdiplus::Color(255,44,44,44));
            RECT r;GetClientRect(window,&r);
            float w=float(thumbnail->GetWidth()),h=float(thumbnail->GetHeight());
            int depth=int(std::min<size_t>(2,drag_paths.size()-1));
            float step=depth==1 ? 12.f : 9.f;
            float pad=depth*step;
            float s=std::min((r.right-10-pad)/w,(r.bottom-10-pad)/h);
            float x=(r.right-w*s-pad)/2,y=(r.bottom-h*s-pad)/2;
            for(int i=depth;i>=0;--i) {
                Gdiplus::RectF card(x+i*step,y+pad-i*step,w*s,h*s);
                Gdiplus::SolidBrush paper(Gdiplus::Color(255,240-i*34,244-i*28,250-i*16));
                graphics.FillRectangle(&paper,card);
                if(!i) graphics.DrawImage(thumbnail,card);
                const bool over = !i && GetWindowLongPtrW(window, GWLP_USERDATA);
                Gdiplus::Pen border(over ? Gdiplus::Color(255,30,148,255) : Gdiplus::Color(255,95,103,121),over ? 3.f : 1.f);
                graphics.DrawRectangle(&border,card);
            }
        }
        EndPaint(window,&ps);return 0;
    }
    case WM_LBUTTONDOWN:{
        POINT pt;GetCursorPos(&pt);
        if(DragDetect(window,pt)){
            KillTimer(window,1);
            std::vector<PCIDLIST_ABSOLUTE> items; std::vector<PIDLIST_ABSOLUTE> owned;
            for(const auto& path:drag_paths)
                if(auto id=ILCreateFromPathW(path.c_str())) { items.push_back(id); owned.push_back(id); }
            if(!items.empty()){
                com_ptr<IShellItemArray> selection;
                com_ptr<IDataObject> data;
                if(SUCCEEDED(SHCreateShellItemArrayFromIDLists(UINT(items.size()),items.data(),selection.put())) &&
                   SUCCEEDED(selection->BindToHandler(nullptr,BHID_DataObject,IID_PPV_ARGS(data.put())))){
                    DWORD result{};
                    SHDoDragDrop(window,data.get(),nullptr,DROPEFFECT_COPY,&result);
                }
            }
            for(auto item:owned) ILFree(item);
            DestroyWindow(window);
        }
        return 0;
    }
    }
    return DefWindowProcW(window,msg,wp,lp);
}
static int show_thumbnail(const wchar_t* path){
    Gdiplus::Image image(path);
    if(image.GetLastStatus()!=Gdiplus::Ok||!image.GetWidth()||!image.GetHeight())return 2;
    thumbnail=&image;
    std::vector<wchar_t> raw(GetEnvironmentVariableW(L"PCS_FILES",nullptr,0));
    if(!raw.empty() && GetEnvironmentVariableW(L"PCS_FILES",raw.data(),DWORD(raw.size()))){
        JsonArray files{nullptr};
        if(JsonArray::TryParse(raw.data(),files)){
            for(auto entry:files){
                if(entry.ValueType()!=JsonValueType::String) continue;
                fs::path file(entry.GetString().c_str());
                std::error_code ec;
                if(fs::is_regular_file(file,ec)) drag_paths.push_back(file);
            }
        }
    }
    if(drag_paths.empty()) drag_paths.emplace_back(path);
    WNDCLASSW wc{};wc.style=CS_DROPSHADOW;wc.hInstance=GetModuleHandleW(nullptr);wc.lpfnWndProc=thumbnail_proc;
    wc.lpszClassName=L"PCSExport";wc.hCursor=LoadCursorW(nullptr,MAKEINTRESOURCEW(32649));
    if(!RegisterClassW(&wc))return 2;
    RECT r;SystemParametersInfoW(SPI_GETWORKAREA,0,&r,0);
    auto window=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_TOPMOST|WS_EX_NOACTIVATE,wc.lpszClassName,L"PhotoCraft Station",
        WS_POPUP,r.right-156,r.top+24,136,136,nullptr,nullptr,wc.hInstance,nullptr);
    if(!window)return 2;
    SetTimer(window,1,9000,nullptr);
    ShowWindow(window,SW_SHOWNOACTIVATE);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}
    return 0;
}
