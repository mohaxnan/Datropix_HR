# Shared helper of demo-up.ps1 / demo-down.ps1 (T-0115): find Git Bash and run a script of this folder with it.
# Never uses WSL's bash.exe (C:\Windows\System32\bash.exe): that one cannot reach Docker Desktop or the Windows tools.
function Find-GitBash {
    $candidates = @()
    $git = Get-Command git.exe -ErrorAction SilentlyContinue
    if ($git) {
        # <Git>\cmd\git.exe or <Git>\mingw64\bin\git.exe -> <Git>\bin\bash.exe
        $gitRoot = Split-Path (Split-Path $git.Source -Parent) -Parent
        $candidates += (Join-Path $gitRoot 'bin\bash.exe')
        $candidates += (Join-Path (Split-Path $gitRoot -Parent) 'bin\bash.exe')
    }
    $candidates += (Join-Path $env:ProgramFiles 'Git\bin\bash.exe')
    if ($env:LOCALAPPDATA) { $candidates += (Join-Path $env:LOCALAPPDATA 'Programs\Git\bin\bash.exe') }
    foreach ($path in $candidates) {
        if ($path -and (Test-Path $path)) { return $path }
    }
    throw 'Git Bash not found. Install Git for Windows (https://git-scm.com/download/win), then run this again.'
}

function Invoke-DemoBash {
    param([string]$Script, [object[]]$Arguments)
    $bash = Find-GitBash
    $path = (Join-Path $PSScriptRoot $Script) -replace '\\', '/'
    & $bash $path @Arguments
    exit $LASTEXITCODE
}
