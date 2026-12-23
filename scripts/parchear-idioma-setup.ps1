param(
    [Parameter(Mandatory = $true)][string]$Path,
    [int]$Language = 0x0C0A, # Español (España); WiX 5 escribe el bundle como 1033 (en-US)
    [int]$Codepage = 0x0000
)

# WiX 5 fija el VERSIONINFO del bundle de Burn a 1033 (en-US) en
# CreateBundleExeCommand. Este script reescribe ese recurso RT_VERSION a
# idioma español para que las propiedades del .exe digan "Español".

$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class W32VersionResource
{
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr LoadLibraryEx(string file, IntPtr hFile, uint flags);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool FreeLibrary(IntPtr module);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr FindResource(IntPtr module, IntPtr name, IntPtr type);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern IntPtr LoadResource(IntPtr module, IntPtr res);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern IntPtr LockResource(IntPtr data);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern uint SizeofResource(IntPtr module, IntPtr res);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr BeginUpdateResource(string file, bool deleteExisting);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool UpdateResource(IntPtr update, IntPtr type, IntPtr name, ushort language, byte[] data, uint size);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EndUpdateResource(IntPtr update, bool discard);

    public static byte[] ReadVersion(string path)
    {
        IntPtr module = LoadLibraryEx(path, IntPtr.Zero, 0x00000002); // LOAD_LIBRARY_AS_DATAFILE
        if (module == IntPtr.Zero) throw new Exception("No se pudo abrir " + path);
        try
        {
            IntPtr res = FindResource(module, new IntPtr(1), new IntPtr(16)); // RT_VERSION
            if (res == IntPtr.Zero) throw new Exception("El archivo no tiene recurso RT_VERSION");
            uint size = SizeofResource(module, res);
            IntPtr data = LockResource(LoadResource(module, res));
            byte[] bytes = new byte[size];
            Marshal.Copy(data, bytes, 0, (int)size);
            return bytes;
        }
        finally { FreeLibrary(module); }
    }

    public static long GetPeEnd(string path)
    {
        using (System.IO.FileStream fs = System.IO.File.OpenRead(path))
        using (System.IO.BinaryReader br = new System.IO.BinaryReader(fs))
        {
            fs.Position = 0x3C;
            int pe = br.ReadInt32();
            fs.Position = pe + 6;
            ushort sections = br.ReadUInt16();
            fs.Position = pe + 20;
            ushort optionalSize = br.ReadUInt16();
            long max = 0;
            long table = pe + 24 + optionalSize;
            for (int i = 0; i < sections; i++)
            {
                fs.Position = table + i * 40 + 16;
                uint rawSize = br.ReadUInt32();
                uint rawPtr = br.ReadUInt32();
                long end = (long)rawPtr + (long)rawSize;
                if (end > max) max = end;
            }
            return max;
        }
    }

    public static void WriteVersion(string path, byte[] data, ushort oldLanguage, ushort newLanguage)
    {
        IntPtr update = BeginUpdateResource(path, false);
        if (update == IntPtr.Zero) throw new Exception("BeginUpdateResource falló para " + path);
        try
        {
            UpdateResource(update, new IntPtr(16), new IntPtr(1), oldLanguage, null, 0);
            if (!UpdateResource(update, new IntPtr(16), new IntPtr(1), newLanguage, data, (uint)data.Length))
                throw new Exception("UpdateResource falló");
        }
        finally
        {
            EndUpdateResource(update, false);
        }
    }
}
'@

function Patch-Bytes([byte[]]$data, [byte[]]$from, [byte[]]$to, [int]$Start = 0) {
    for ($i = $Start; $i -le $data.Length - $from.Length; $i++) {
        $ok = $true
        for ($j = 0; $j -lt $from.Length; $j++) {
            if ($data[$i + $j] -ne $from[$j]) { $ok = $false; break }
        }
        if ($ok) {
            for ($j = 0; $j -lt $to.Length; $j++) { $data[$i + $j] = $to[$j] }
            return $i
        }
    }
    return -1
}

$full = (Resolve-Path $Path).Path
$old = 0x0409
$oldKey = [Text.Encoding]::Unicode.GetBytes(('{0:x4}{1:x4}' -f $old, $Codepage))
$newKey = [Text.Encoding]::Unicode.GetBytes(('{0:x4}{1:x4}' -f $Language, $Codepage))
$oldTrans = [byte[]](@(($old -band 0xFF), (($old -shr 8) -band 0xFF), ($Codepage -band 0xFF), (($Codepage -shr 8) -band 0xFF)))
$newTrans = [byte[]](@(($Language -band 0xFF), (($Language -shr 8) -band 0xFF), ($Codepage -band 0xFF), (($Codepage -shr 8) -band 0xFF)))

$data = [W32VersionResource]::ReadVersion($full)
$keyPos = Patch-Bytes $data $oldKey $newKey
if ($keyPos -lt 0) {
    Write-Host "El VERSIONINFO de ${Path} ya está en $('{0:x4}' -f $Language)"
    exit 0
}
$transPos = Patch-Bytes $data $oldTrans $newTrans $keyPos
if ($transPos -lt 0) {
    throw "No se encontró la traducción (Translation) en el VERSIONINFO de $Path"
}

# EndUpdateResource reescribe el PE y descarta el contenedor adjunto de Burn
# (que va como overlay al final del .exe): hay que re-agregarlo.
$all = [IO.File]::ReadAllBytes($full)
$peEnd = [W32VersionResource]::GetPeEnd($full)
[W32VersionResource]::WriteVersion($full, $data, [uint16]$old, [uint16]$Language)
if ($peEnd -lt $all.Length) {
    $fs = [IO.File]::Open($full, [IO.FileMode]::Append, [IO.FileAccess]::Write)
    try { $fs.Write($all, [int]$peEnd, [int]($all.Length - $peEnd)) } finally { $fs.Close() }
}
$info = (Get-Item $full).VersionInfo
Write-Host "Idioma del VERSIONINFO de ${Path}: $($info.Language)"
