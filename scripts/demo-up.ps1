# Windows wrapper for scripts/demo-up.sh (T-0115): runs it with Git Bash (installed with Git for Windows).
#   powershell -ExecutionPolicy Bypass -File scripts\demo-up.ps1
# Same knobs as the bash script (DEMO_*_PORT in the environment or in infra\docker\demo\.env).
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'demo-bash.ps1')
Invoke-DemoBash -Script 'demo-up.sh' -Arguments $args
