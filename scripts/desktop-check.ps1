# Runs the engine tests, then the desktop's secret-store tests, on Windows and
# prints a short pass/fail line for each.
# Usage (PowerShell, from the repo root): .\scripts\desktop-check.ps1
# No test here touches the real Credential Manager: the vault-key rules run
# against a fake, and every vault lives in a temporary folder.
$ErrorActionPreference = 'Continue'
$failed = 0

$packages = 'alcedo-core','alcedo-html','alcedo-store','alcedo-imap','alcedo-smtp',
            'alcedo-oauth','alcedo-sync','alcedo-pgp','alcedo-app','alcedo-i18n'
$cargoArgs = @('test')
foreach ($p in $packages) { $cargoArgs += '-p'; $cargoArgs += $p }

& cargo @cargoArgs
if ($LASTEXITCODE -eq 0) {
    Write-Host 'PASS: engine crates build and pass their tests on Windows.' -ForegroundColor Green
} else {
    Write-Host "FAIL: engine tests: cargo test exited with code $LASTEXITCODE." -ForegroundColor Red
    $failed = $LASTEXITCODE
}

# The secrets vault (secret_vault) and the store choice, Keychain rules and
# vault-key rules (secret_stores). Builds the desktop crate, not its web front end.
& cargo test --manifest-path desktop/src-tauri/Cargo.toml -- secret_vault secret_stores
if ($LASTEXITCODE -eq 0) {
    Write-Host 'PASS: the desktop secret stores pass their tests on Windows.' -ForegroundColor Green
} else {
    Write-Host "FAIL: desktop secret-store tests: cargo test exited with code $LASTEXITCODE." -ForegroundColor Red
    if ($failed -eq 0) { $failed = $LASTEXITCODE }
}

exit $failed
