@echo off
rem DATARESCUE launcher for Windows.
rem Builds the release binary on first use, then forwards every argument.
setlocal
set "ROOT=%~dp0"
set "BIN=%ROOT%target\release\datarescue.exe"
if not exist "%BIN%" (
  echo [DATARESCUE] building release binary, first run only...
  pushd "%ROOT%"
  cargo build --release -p datarescue
  if errorlevel 1 (
    popd
    echo [DATARESCUE] build failed.
    exit /b 2
  )
  popd
)
"%BIN%" %*
exit /b %ERRORLEVEL%
