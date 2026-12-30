# Installs Mahito on Windows from a release: `ma`, and the add-in if Autodesk Fusion is there.
# Running it again upgrades. scripts/install.sh does the same on macOS.
#
#   $env:MAHITO_VERSION = 'v0.1.0'   another release than the latest
#   $env:MAHITO_ARCHIVE = 'file'     a downloaded mahito-windows-x64.zip instead of a release
#   $env:MAHITO_PREFIX = 'dir'       another place than %LOCALAPPDATA%\Programs\Mahito
#   $env:MAHITO_NO_FUSION = '1'      leave Fusion alone
#
# Runs on the PowerShell 5.1 that Windows comes with. It is made to be piped into `iex`, where
# `exit` would close the window: whatever goes wrong is thrown.

function Install-Mahito {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'  # Its progress bar makes 5.1 download many times slower.
    $repo = 'scentronix/mahito'
    $archive = 'mahito-windows-x64.zip'
    $version = $env:MAHITO_VERSION
    $prefix = if ($env:MAHITO_PREFIX) { $env:MAHITO_PREFIX } else { Join-Path $env:LOCALAPPDATA 'Programs\Mahito' }
    $prefix = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($prefix)

    if (-not [Environment]::Is64BitOperatingSystem) { throw 'Mahito needs a 64-bit Windows.' }

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('mahito-' + [Guid]::NewGuid())
    New-Item -ItemType Directory $tmp | Out-Null
    try {
        $zip = Join-Path $tmp $archive
        if ($env:MAHITO_ARCHIVE) {
            Copy-Item $env:MAHITO_ARCHIVE $zip
        } else {
            Write-Host "Downloading Mahito $(if ($version) { $version } else { '(latest)' })"
            [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
            $from = if ($version) { "download/$version" } else { 'latest/download' }
            foreach ($name in $archive, 'SHA256SUMS') {
                try {
                    Invoke-WebRequest "https://github.com/$repo/releases/$from/$name" -OutFile (Join-Path $tmp $name) -UseBasicParsing
                } catch {
                    # While the repository is private only someone logged in with `gh` can download from it.
                    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
                        throw "$name cannot be downloaded. Is there a connection to github.com? If $repo is private, install gh (winget install GitHub.cli), run 'gh auth login' and try again."
                    }
                    $which = @(if ($version) { $version })
                    gh release download @which --repo $repo --pattern $name --dir $tmp --clobber
                    if ($LASTEXITCODE -ne 0) { throw "$name cannot be downloaded from $repo." }
                }
            }
            $line = Get-Content (Join-Path $tmp 'SHA256SUMS') | Where-Object { $_.EndsWith(" $archive") }
            if (-not $line -or (Get-FileHash $zip -Algorithm SHA256).Hash -ne ("$line" -split '\s+')[0]) {
                throw "$archive is not the file that was released. Nothing was installed."
            }
        }
        $files = Join-Path $tmp 'files'
        Expand-Archive $zip $files
        & (Join-Path $files 'ma.exe') --version | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'This ma does not run here. Nothing was installed.' }

        New-Item -ItemType Directory -Force $prefix | Out-Null
        Get-ChildItem $prefix -Filter '*.old' | Remove-Item -Force -ErrorAction SilentlyContinue
        foreach ($name in 'ma.exe', '_mahito.pyd') {
            $to = Join-Path $prefix $name
            # Windows does not write over a program that runs, such as an MCP server. It can be
            # moved aside, and the next upgrade clears it away.
            $old = "$to.$([Guid]::NewGuid()).old"
            if (Test-Path $to) { Move-Item $to $old }
            try {
                Move-Item (Join-Path $files $name) $to
            } catch {
                if (Test-Path $old) { Move-Item $old $to }
                throw
            }
        }
        Get-ChildItem $prefix -Filter '*.old' | Remove-Item -Force -ErrorAction SilentlyContinue
    } finally {
        Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }

    $ma = Join-Path $prefix 'ma.exe'
    Write-Host "Installed $(& $ma --version) in $prefix"

    if (-not $env:MAHITO_NO_FUSION -and (Test-Path (Join-Path $env:APPDATA 'Autodesk\Autodesk Fusion 360\API'))) {
        Write-Host ''
        & $ma install
        if ($LASTEXITCODE -ne 0) { Write-Warning "Fusion's add-in was not installed. 'ma install' tries again." }
    }

    # Read and written as it is stored: what others put there as %NAME% has to stay that.
    $key = 'HKCU:\Environment'
    $path = (Get-Item $key).GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    if (($path -split ';') -notcontains $prefix) {
        Set-ItemProperty $key Path ((@($path.TrimEnd(';'), $prefix) | Where-Object { $_ }) -join ';') -Type ExpandString
        # Setting any variable this way tells programs that are running that the environment changed.
        [Environment]::SetEnvironmentVariable('MAHITO_INSTALLED', $null, 'User')
        Write-Host ''
        Write-Host "Added $prefix to your PATH. Terminals that were open already need to be opened again."
    }
    if (($env:Path -split ';') -notcontains $prefix) { $env:Path = "$env:Path;$prefix" }
}

Install-Mahito
