@echo off
setlocal
cd /d "%~dp0"
if not exist target\release\bibledesk-church-server.exe (
 echo Review binary is not built. Run cargo build --locked --offline --release.
 pause
 exit /b 1
)
target\release\bibledesk-church-server.exe serve church-review.sqlite 45819
