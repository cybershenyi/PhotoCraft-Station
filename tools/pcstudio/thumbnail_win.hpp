#include <shlobj.h>
// A no-activate thumbnail keeps the receiving application in the foreground.
static Gdiplus::Image* thumbnail;
static fs::path drag_path;
static LRESULT CALLBACK thumbnail_proc(HWND window,UINT msg,WPARAM wp,LPARAM lp) {
    switch(msg){
    case WM_MOUSEACTIVATE:return MA_NOACTIVATE;
    case WM_TIMER:case WM_RBUTTONUP:DestroyWindow(window);return 0;
    case WM_DESTROY:PostQuitMessage(0);return 0;
    case WM_PAINT:{
        PAINTSTRUCT ps;HDC dc=BeginPaint(window,&ps);
        {
            Gdiplus::Graphics graphics(dc);
            graphics.Clear(Gdiplus::Color(255,44,44,44));
            RECT r;GetClientRect(window,&r);
            float w=float(thumbnail->GetWidth()),h=float(thumbnail->GetHeight());
            float s=std::min((r.right-10)/w,(r.bottom-10)/h);
            graphics.DrawImage(thumbnail,(r.right-w*s)/2,(r.bottom-h*s)/2,w*s,h*s);
        }
        EndPaint(window,&ps);return 0;
    }
    case WM_LBUTTONDOWN:{
        POINT pt;GetCursorPos(&pt);
        if(DragDetect(window,pt)){
            KillTimer(window,1);
            auto pidl=ILCreateFromPathW(drag_path.c_str());
            if(pidl){
                com_ptr<IShellFolder> folder;PCUITEMID_CHILD item{};
                if(SUCCEEDED(SHBindToParent(pidl,IID_PPV_ARGS(folder.put()),&item))){
                    com_ptr<IDataObject> data;
                    if(SUCCEEDED(folder->GetUIObjectOf(window,1,&item,IID_IDataObject,nullptr,data.put_void()))){
                        DWORD result{};
                        SHDoDragDrop(window,data.get(),nullptr,DROPEFFECT_COPY,&result);
                    }
                }
                ILFree(pidl);
            }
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
    drag_path=path;thumbnail=&image;
    WNDCLASSW wc{};wc.hInstance=GetModuleHandleW(nullptr);wc.lpfnWndProc=thumbnail_proc;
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
