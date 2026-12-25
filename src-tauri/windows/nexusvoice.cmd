@rem Without a command the app opens, and the terminal should not wait for it.
@if "%~1"=="" (start "" "%~dp0..\nexusvoice.exe") else ("%~dp0..\nexusvoice.exe" %*)
