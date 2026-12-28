# Simula un clic sull'icona del Guardiano, senza muovere il mouse.
$tipo = Add-Type -PassThru -Name Finestre -Namespace Prove -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string classe, string titolo);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr f, uint m, IntPtr w, IntPtr l);
'@
$f = $tipo::FindWindowW('GuardianoIcona', 'GuardianoIcona')
if ($f -eq [IntPtr]::Zero) { Write-Output 'assente'; exit 1 }
# 0x8001 = messaggio dell'icona, 0x0202 = tasto sinistro rilasciato
[void]$tipo::PostMessageW($f, 0x8001, [IntPtr]::Zero, [IntPtr]0x0202)
Write-Output 'cliccata'
