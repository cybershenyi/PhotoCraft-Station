// GDI+ preview and transparent PNG overlay. Input is the same Style JSON used on macOS.
static int stamp_image(int w,int h) {
    using namespace Gdiplus;
    if(w<1||h<1||uint64_t(w)*h>128000000) return 2;
    auto s=JsonObject::Parse(to_hstring(read_input()));
    auto label=s.GetNamedString(L"label");
    int design=int(s.GetNamedNumber(L"design")),pattern=int(s.GetNamedNumber(L"pattern"));
    float axis=float(std::min(w,h)), u=std::max(1.f,float(axis*s.GetNamedNumber(L"size")/100));
    float gap=float(axis*s.GetNamedNumber(L"spacing")/100), angle=-float(s.GetNamedNumber(L"tilt"));
    BYTE rgb=s.GetNamedBoolean(L"black")?0:255;
    Color ink(BYTE(s.GetNamedNumber(L"strength")*2.55+.5),rgb,rgb,rgb);
    Bitmap bmp(w,h,PixelFormat32bppARGB);
    if(bmp.GetLastStatus()!=Ok) return 2;
    Graphics g(&bmp);g.Clear(Color(0,0,0,0));g.SetSmoothingMode(SmoothingModeAntiAlias);
    g.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);
    Font font(L"Microsoft YaHei UI",u,FontStyleBold,UnitPixel);
    if(font.GetLastStatus()!=Ok) return 2;
    RectF rect; PointF center(0,0);
    StringFormat fmt;fmt.SetAlignment(StringAlignmentCenter);fmt.SetLineAlignment(StringAlignmentCenter);
    g.MeasureString(label.c_str(),-1,&font,center,&fmt,&rect);
    SolidBrush brush(ink); Pen pen(ink,std::max(.7f,.055f*u));
    float x=rect.Width/2+.65f*u,y=rect.Height/2+.33f*u;
    float fit=std::min({1.f,w*.46f/x,h*.46f/y});
    auto draw=[&](float px,float py){
        auto saved=g.Save();g.TranslateTransform(px,py);g.ScaleTransform(fit,fit);
        auto line=[&](float a,float b,float c,float d){g.DrawLine(&pen,a,b,c,d);};
        switch(design){
        case 1:line(-x,y,x,y);line(-x,-y,x,-y);break;
        case 2:g.DrawArc(&pen,-x,-u*.4f,.7f*u,.7f*u,55.f,245.f);
            for(int i=0;i<4;++i){float a=i*.785398f;line(x-u*.22f-u*.28f*cosf(a),-u*.28f*sinf(a),x-u*.22f+u*.28f*cosf(a),u*.28f*sinf(a));} break;
        case 3:for(int k=0;k<2;++k)for(int i=0;i<100;++i){
            auto wave=[&](int j){return y-u*(.15f*k+.1f*sinf(j*.25f));};
            line(x*(i/50.f-1),wave(i),x*((i+1)/50.f-1),wave(i+1));} break;
        case 4:g.DrawRectangle(&pen,-x,-y,2*x,2*y);pen.SetDashStyle(DashStyleDash);
            line(-x+.35f*u,-y,-x+.35f*u,y);pen.SetDashStyle(DashStyleSolid);break;
        case 5:for(int i:{-1,1})for(int j:{-1,1}){line(i*x,j*y,i*(x-u*.46f),j*y);line(i*x,j*y,i*x,j*(y-u*.46f));}break;
        case 6:g.DrawEllipse(&pen,-x,-y,2*x,2*y);g.FillEllipse(&brush,x*.7f,-y*.8f,u*.2f,u*.2f);break;
        case 7:pen.SetDashStyle(DashStyleDot);g.DrawRectangle(&pen,-x,-y,2*x,2*y);pen.SetDashStyle(DashStyleSolid);break;
        }
        g.DrawString(label.c_str(),-1,&font,center,&fmt,&brush);g.Restore(saved);
    };
    if(pattern==2) draw(w-x*fit-axis*.035f,h-y*fit-axis*.035f);
    else {
        g.TranslateTransform(w/2.f,h/2.f);g.RotateTransform(angle);
        if(pattern==1) draw(0,0);
        else {
            float a=angle*.017453293f,dx=std::max(5.f,2*x*fit+gap),dy=std::max(6.f,3.2f*y*fit+gap);
            int m=2+int((w*fabsf(cosf(a))+h*fabsf(sinf(a)))/(2*dx));
            int n=2+int((h*fabsf(cosf(a))+w*fabsf(sinf(a)))/(2*dy));
            if(int64_t(m)*n>125000) return 2;
            for(int j=-n;j<=n;++j)for(int i=-m;i<=m;++i)draw(dx*(i+(j%2)*.5f),dy*j);
        }
    }
    g.Flush();
    com_ptr<IStream> stream;
    check_hresult(CreateStreamOnHGlobal(nullptr,TRUE,stream.put()));
    CLSID png{0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    if(bmp.Save(stream.get(),&png)!=Ok)return 2;
    HGLOBAL mem;STATSTG stat{};
    check_hresult(stream->Stat(&stat,STATFLAG_NONAME));
    check_hresult(GetHGlobalFromStream(stream.get(),&mem));
    auto data=static_cast<char*>(GlobalLock(mem));
    if(!data)return 2;
    std::cout.write(data,stat.cbSize.QuadPart);GlobalUnlock(mem);return 0;
}
