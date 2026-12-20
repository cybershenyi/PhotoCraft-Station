@echo off
setlocal
rem Run in an x64 Native Tools Command Prompt with a Windows 10/11 SDK.
pushd "%~dp0..\.."
if not defined CRAFT_I18N_DIR exit /b 2
set CRAFT_I18N_REQUIRED=1
set PHOTOCRAFT_REQUIRE_WINRES=1
set "out=target\station-win"
if not exist "%out%" mkdir "%out%"
cargo build --locked --release -p photocraft --bin photocraft || exit /b 1
copy /y target\release\photocraft.exe "%out%\" || exit /b 1
cl /nologo /std:c++20 /EHsc /MT /O1 /utf-8 tools\pcstudio\station_win.cpp /Fo:target\station_win.obj /Fe:target\station_win.exe /link /subsystem:windows /entry:wmainCRTStartup windowsapp.lib kernel32.lib user32.lib gdi32.lib ole32.lib gdiplus.lib shlwapi.lib shell32.lib winmm.lib || exit /b 1
for %%a in (proof recognize player ambience) do copy /y target\station_win.exe "%out%\%%a.exe" || exit /b 1
for %%a in (LICENSE-APACHE LICENSE-MIT NOTICE README.md RELEASE-HISTORY.md assets\app-icon\LICENSE.txt crates\ui-egui\src\dialogs\export_dialog\studio\icons\LICENSE-Patchy) do copy /y "%%a" "%out%\" || exit /b 1
xcopy licenses "%out%\licenses\" /e /i /y || exit /b 1
popd
