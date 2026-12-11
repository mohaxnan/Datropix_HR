# Windows wrapper for scripts/demo-down.sh (T-0115): stop the demo and remove its volumes.
#   powershell -ExecutionPolicy Bypass -File scripts\demo-down.ps1 [--purge]
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'demo-bash.ps1')
Invoke-DemoBash -Script 'demo-down.sh' -Arguments $args
