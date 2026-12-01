using BrightDeck.App.Services.Brightness;
using CommunityToolkit.Mvvm.ComponentModel;

namespace BrightDeck.App.ViewModels;

/// <summary>フライアウトのモニター 1 枚分。</summary>
public sealed partial class MonitorViewModel : ObservableObject, IDisposable
{
    private readonly IBrightnessBackend? _backend;
    private readonly CoalescingWriter? _brightnessWriter;
    private readonly CoalescingWriter? _contrastWriter;
    private bool _syncing;

    internal MonitorViewModel(DisplayInfo info, IBrightnessBackend? backend, int brightness, int? contrast)
    {
        Info = info;
        _backend = backend;
        Id = info.Id;
        Glyph = Glyphs.ForMonitor(info.IsInternal);
        IsPrimary = info.IsPrimary;
        IsSupported = backend is not null;
        HasContrast = backend?.SupportsContrast == true;
        Name = DefaultName;
        UpdateSubName();

        if (backend is not null)
        {
            _brightnessWriter = new CoalescingWriter(backend.WriteBrightness, $"{info.Label} の明るさ");
            _contrastWriter = new CoalescingWriter(backend.WriteContrast, $"{info.Label} のコントラスト");
        }

        SyncFromSystem(brightness, contrast);
    }

    internal DisplayInfo Info { get; }

    /// <summary>ユーザーが明るさを変えた（まとめて動かすスライダーとトレイアイコンを合わせるため）。</summary>
    internal event EventHandler? BrightnessEdited;

    public string Id { get; }

    /// <summary>名前を変えていないときの名前（機種名、取れなければ「ディスプレイ 1 (メイン)」）。</summary>
    public string DefaultName => string.IsNullOrWhiteSpace(Info.FriendlyName) ? Info.Label : Info.FriendlyName;

    [ObservableProperty]
    public partial string Name { get; set; }

    [ObservableProperty]
    public partial string SubName { get; set; } = "";

    [ObservableProperty]
    public partial string Glyph { get; set; }

    [ObservableProperty]
    public partial bool IsPrimary { get; set; }

    [ObservableProperty]
    public partial bool IsSupported { get; set; }

    [ObservableProperty]
    public partial bool HasContrast { get; set; }

    /// <summary>コントラストの行を開いているか。</summary>
    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(ExpandGlyph))]
    public partial bool IsExpanded { get; set; }

    public string ExpandGlyph => IsExpanded ? Glyphs.ChevronUp : Glyphs.ChevronDown;

    [ObservableProperty]
    public partial double Brightness { get; set; }

    [ObservableProperty]
    public partial double Contrast { get; set; }

    public int Percent => (int)Math.Round(Brightness);

    internal string Kind => _backend?.Kind ?? "非対応";

    /// <summary>書き込み中は、モニターから読み直した値で表示を戻さない。</summary>
    internal bool IsWriting => _brightnessWriter?.IsBusy == true || _contrastWriter?.IsBusy == true;

    internal IBrightnessBackend? Backend => _backend;

    /// <summary>
    /// ユーザー（またはホットキー・プリセット）が値を変えるたびに増える番号。モニターから読み直した値を反映するとき、
    /// 読み始めてから変えられていたら古い値なので捨てる。
    /// </summary>
    internal int EditVersion { get; private set; }

    internal void ApplyName(string? customName)
    {
        Name = string.IsNullOrWhiteSpace(customName) ? DefaultName : customName.Trim();
        UpdateSubName();
    }

    /// <summary>モニターから読んだ値を表示に反映する（書き込みはしない）。</summary>
    internal void SyncFromSystem(int? brightness, int? contrast)
    {
        _syncing = true;
        try
        {
            if (brightness is { } b)
            {
                Brightness = b;
            }

            if (contrast is { } c)
            {
                Contrast = c;
            }
        }
        finally
        {
            _syncing = false;
        }
    }

    /// <summary>コードから明るさを変える（ホットキー・プリセット・まとめて動かすスライダー）。</summary>
    internal void SetBrightness(int percent)
    {
        if (!IsSupported)
        {
            return;
        }

        Brightness = Math.Clamp(percent, 0, 100);
    }

    /// <summary>書き込み待ちの値を書き終えてから（長くても 1 秒）、モニターとの接続を閉じる。時間がかかるので UI スレッドから呼ばない。</summary>
    public void Dispose()
    {
        var timeout = TimeSpan.FromSeconds(1);
        _brightnessWriter?.WaitIdle(timeout);
        _contrastWriter?.WaitIdle(timeout);
        _backend?.Dispose();
    }

    partial void OnBrightnessChanged(double value)
    {
        OnPropertyChanged(nameof(Percent));
        if (_syncing || _brightnessWriter is null)
        {
            return;
        }

        EditVersion++;
        _brightnessWriter.Post((int)Math.Round(value));
        BrightnessEdited?.Invoke(this, EventArgs.Empty);
    }

    partial void OnContrastChanged(double value)
    {
        if (_syncing || _contrastWriter is null)
        {
            return;
        }

        EditVersion++;
        _contrastWriter.Post((int)Math.Round(value));
    }

    /// <summary>コードからコントラストを変える（探し直しの前後で値を引き継ぐとき）。</summary>
    internal void SetContrast(int percent)
    {
        if (HasContrast)
        {
            Contrast = Math.Clamp(percent, 0, 100);
        }
    }

    private void UpdateSubName()
    {
        // 名前を機種名にしているときは番号を、番号にしているときは方式だけを添える
        var parts = new List<string>(2);
        if (Name != Info.Label)
        {
            parts.Add(Info.Label);
        }

        parts.Add(_backend?.Kind ?? "明るさを変えられません");
        SubName = string.Join("・", parts);
    }
}

/// <summary>すべてのモニターをまとめて動かすスライダー。</summary>
public sealed partial class AllMonitorsViewModel : ObservableObject
{
    private bool _syncing;

    /// <summary>ユーザーがスライダーを動かした。引数は新しい明るさ。</summary>
    internal event EventHandler<int>? Edited;

    [ObservableProperty]
    public partial double Brightness { get; set; }

    [ObservableProperty]
    public partial bool IsVisible { get; set; }

    internal void Sync(int value)
    {
        _syncing = true;
        try
        {
            Brightness = value;
        }
        finally
        {
            _syncing = false;
        }
    }

    partial void OnBrightnessChanged(double value)
    {
        if (!_syncing)
        {
            Edited?.Invoke(this, (int)Math.Round(value));
        }
    }
}
