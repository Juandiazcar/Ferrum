# Prints the keys down in the console of process $ProcessId that nobody has read yet, as UTF-16
# numbers. It only looks: the keys stay there.
param([int]$ProcessId)

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class ConsoleInput {
    [DllImport("kernel32", SetLastError = true)] static extern bool FreeConsole();
    [DllImport("kernel32", SetLastError = true)] static extern bool AttachConsole(uint pid);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFileW(string name, uint access, uint share, IntPtr security,
        uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool GetNumberOfConsoleInputEvents(IntPtr h, out uint count);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool PeekConsoleInputW(IntPtr h, byte[] records, uint length, out uint read);

    static string Error(string what) { return what + " failed: " + Marshal.GetLastWin32Error(); }

    public static string Read(uint pid) {
        FreeConsole();
        if (!AttachConsole(pid)) return Error("AttachConsole");
        IntPtr input = CreateFileW("CONIN$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        if (input == new IntPtr(-1)) return Error("CONIN$");
        uint count, read;
        if (!GetNumberOfConsoleInputEvents(input, out count)) return Error("GetNumberOfConsoleInputEvents");
        var text = new StringBuilder("unread:");
        if (count == 0) return text.ToString();
        const int size = 20; // INPUT_RECORD
        var records = new byte[256 * size];
        if (!PeekConsoleInputW(input, records, 256, out read)) return Error("PeekConsoleInputW");
        for (int i = 0; i < read; i++) {
            if (BitConverter.ToUInt16(records, i * size) == 1 && BitConverter.ToInt32(records, i * size + 4) != 0)
                text.Append(" " + BitConverter.ToUInt16(records, i * size + 14).ToString("x"));
        }
        return text.ToString();
    }
}
'@

[ConsoleInput]::Read($ProcessId)
