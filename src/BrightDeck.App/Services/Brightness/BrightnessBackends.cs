using System.Management;
using BrightDeck.App.Win32;
using BrightDeck.Core.Brightness;

namespace BrightDeck.App.Services.Brightness;

/// <summary>1 台のモニターの明るさを読み書きする方法。読み書きは時間がかかるので UI スレッドから呼ばない。</summary>
internal interface IBrightnessBackend : IDisposable
{
    /// <summary>画面に出す方式名（「DDC/CI」など）。</summary>
    string Kind { get; }

    bool SupportsContrast { get; }

    int? ReadBrightness();

    int? ReadContrast();

    void WriteBrightness(int percent);

    void WriteContrast(int percent);
}

/// <summary>
/// 外付けモニター。モニターの設定を PC から操作する DDC/CI（MCCS の VCP コード）で読み書きする。
/// モニター側の OSD メニューで DDC/CI がオフになっていると使えない。
/// </summary>
internal sealed class DdcBackend : IBrightnessBackend
{
    private readonly PhysicalMonitor[] _monitors;
    private readonly Lock _io = new();
    private readonly Dictionary<byte, uint> _maximum = [];
    private bool _disposed;

    private DdcBackend(PhysicalMonitor[] monitors)
    {
        _monitors = monitors;
    }

    public string Kind => "DDC/CI";

    public bool SupportsContrast { get; private set; }

    /// <summary>モニターに明るさを問い合わせ、答えが返ってきたら使える。だめなら null。</summary>
    public static DdcBackend? TryCreate(IntPtr hmonitor, out int brightness, out int? contrast)
    {
        brightness = 0;
        contrast = null;
        if (!DisplayNativeMethods.GetNumberOfPhysicalMonitorsFromHMONITOR(hmonitor, out var count) || count == 0)
        {
            return null;
        }

        var monitors = new PhysicalMonitor[count];
        if (!DisplayNativeMethods.GetPhysicalMonitorsFromHMONITOR(hmonitor, count, monitors))
        {
            return null;
        }

        var backend = new DdcBackend(monitors);
        if (backend.ReadBrightness() is not { } value)
        {
            backend.Dispose();
            return null;
        }

        brightness = value;
        contrast = backend.ReadContrast();
        backend.SupportsContrast = contrast is not null;
        return backend;
    }

    public int? ReadBrightness() => Read(DisplayNativeMethods.VcpBrightness);

    public int? ReadContrast() => Read(DisplayNativeMethods.VcpContrast);

    public void WriteBrightness(int percent) => Write(DisplayNativeMethods.VcpBrightness, percent);

    public void WriteContrast(int percent) => Write(DisplayNativeMethods.VcpContrast, percent);

    public void Dispose()
    {
        lock (_io)
        {
            if (_disposed)
            {
                return;
            }

            _disposed = true;
            foreach (var monitor in _monitors)
            {
                DisplayNativeMethods.DestroyPhysicalMonitor(monitor.Handle);
            }
        }
    }

    private int? Read(byte code)
    {
        lock (_io)
        {
            if (_disposed)
            {
                return null;
            }

            // DDC/CI はたまに答えを取りこぼすので、少し待って数回試す
            for (var attempt = 0; attempt < 3; attempt++)
            {
                if (DisplayNativeMethods.GetVCPFeatureAndVCPFeatureReply(_monitors[0].Handle, code, out _, out var current, out var maximum) && maximum > 0)
                {
                    _maximum[code] = maximum;
                    return BrightnessMath.ToPercent(current, maximum);
                }

                Thread.Sleep(40);
            }

            return null;
        }
    }

    private void Write(byte code, int percent)
    {
        lock (_io)
        {
            if (_disposed)
            {
                return;
            }

            var maximum = _maximum.GetValueOrDefault(code, 100u);
            var value = BrightnessMath.FromPercent(percent, maximum);

            // 複製表示で 1 つの画面に複数台あるときは、全部に同じ値を送る
            foreach (var monitor in _monitors)
            {
                if (!DisplayNativeMethods.SetVCPFeature(monitor.Handle, code, value))
                {
                    // 取りこぼしたときに 1 回だけ送り直す
                    Thread.Sleep(40);
                    DisplayNativeMethods.SetVCPFeature(monitor.Handle, code, value);
                }
            }
        }
    }
}

/// <summary>ノート PC などの内蔵画面。Windows の WMI（WmiMonitorBrightness）で読み書きする。</summary>
internal sealed class WmiBackend : IBrightnessBackend
{
    private const string Scope = @"root\WMI";
    private readonly Lock _io = new();

    private WmiBackend()
    {
    }

    public string Kind => "内蔵ディスプレイ";

    public bool SupportsContrast => false;

    public static WmiBackend? TryCreate(out int brightness)
    {
        var backend = new WmiBackend();
        if (backend.ReadBrightness() is { } value)
        {
            brightness = value;
            return backend;
        }

        brightness = 0;
        return null;
    }

    public int? ReadBrightness()
    {
        lock (_io)
        {
            try
            {
                using var searcher = new ManagementObjectSearcher(Scope, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE");
                using var results = searcher.Get();
                foreach (var item in results)
                {
                    using (item)
                    {
                        return BrightnessMath.Clamp(Convert.ToInt32(item["CurrentBrightness"]));
                    }
                }
            }
            catch (Exception ex) when (ex is ManagementException or System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
            {
                // 外付けモニターだけの PC では「サポートされていません」になる
            }

            return null;
        }
    }

    public int? ReadContrast() => null;

    public void WriteBrightness(int percent)
    {
        lock (_io)
        {
            using var searcher = new ManagementObjectSearcher(Scope, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE");
            using var results = searcher.Get();
            foreach (var item in results)
            {
                using (item)
                {
                    // 引数は (Timeout 秒, Brightness %)。Timeout は 0 で「ずっと」
                    ((ManagementObject)item).InvokeMethod("WmiSetBrightness", [(uint)0, (byte)BrightnessMath.Clamp(percent)]);
                }
            }
        }
    }

    public void WriteContrast(int percent)
    {
    }

    public void Dispose()
    {
    }
}

/// <summary>
/// スライダーを動かしている間の書き込みをまとめる。書いている最中に来た値は最後の 1 つだけを残し、
/// 書き終わったらそれを書く（DDC/CI は 1 回に数十ミリ秒かかるため、全部送ると遅れて追いかけてくる）。
/// </summary>
internal sealed class CoalescingWriter(Action<int> write, string label)
{
    private readonly Lock _lock = new();
    private int? _pending;
    private bool _running;

    /// <summary>書き込み中か、書く値が残っているか。</summary>
    public bool IsBusy
    {
        get
        {
            lock (_lock)
            {
                return _running;
            }
        }
    }

    /// <summary>書き込み待ちが無くなるまで待つ（終了やモニターの探し直しで接続を閉じる前に使う）。</summary>
    public void WaitIdle(TimeSpan timeout)
    {
        var deadline = Environment.TickCount64 + (long)timeout.TotalMilliseconds;
        while (IsBusy && Environment.TickCount64 < deadline)
        {
            Thread.Sleep(10);
        }
    }

    public void Post(int value)
    {
        lock (_lock)
        {
            _pending = value;
            if (_running)
            {
                return;
            }

            _running = true;
        }

        _ = Task.Run(Loop);
    }

    private void Loop()
    {
        while (true)
        {
            int value;
            lock (_lock)
            {
                if (_pending is not { } pending)
                {
                    _running = false;
                    return;
                }

                value = pending;
                _pending = null;
            }

            try
            {
                write(value);
            }
            catch (Exception ex)
            {
                Log.Error($"{label} の書き込みに失敗 ({value}%)", ex);
            }
        }
    }
}
