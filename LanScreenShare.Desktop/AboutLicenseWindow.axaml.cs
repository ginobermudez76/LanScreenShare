using System;
using System.Diagnostics;
using System.IO;
using System.Threading.Tasks;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Input.Platform;
using LanScreenShare.Core.Licensing;

namespace LanScreenShare.Desktop
{
    public partial class AboutLicenseWindow : Window
    {
        private readonly CorrespondingSourceOffer _offer;

        public AboutLicenseWindow()
            : this(CorrespondingSourceOffer.ForAssembly(typeof(AboutLicenseWindow).Assembly))
        {
        }

        public AboutLicenseWindow(CorrespondingSourceOffer offer)
        {
            InitializeComponent();
            _offer = offer ?? throw new ArgumentNullException(nameof(offer));

            PopulateOfferMetadata();
            WireWindowInteractions();
        }

        public static void ShowIfVisible(Window owner)
        {
            ArgumentNullException.ThrowIfNull(owner);
            if (!owner.IsVisible)
            {
                return;
            }

            var dialog = new AboutLicenseWindow();
            _ = dialog.ShowDialog(owner);
        }

        private void PopulateOfferMetadata()
        {
            var revisionSuffix = string.IsNullOrEmpty(_offer.ShortRevision)
                ? string.Empty
                : $" ({_offer.ShortRevision})";

            SetTextBlockText(
                "VersionSummaryText",
                $"Versión {_offer.DisplayVersion}{revisionSuffix} · {CorrespondingSourceOffer.SpdxLicenseId}");
            SetSelectableText("AppSourceUrlText", _offer.ApplicationSourceUrl);
            SetSelectableText("SkiaSourceUrlText", CorrespondingSourceOffer.NativeSkiaReleaseUrl);
        }

        private void WireWindowInteractions()
        {
            var headerDrag = this.FindControl<Grid>("HeaderDragGrid");
            if (headerDrag != null)
            {
                headerDrag.PointerPressed += OnHeaderPointerPressed;
            }

            this.KeyDown += OnWindowKeyDown;
            WireButton("CloseWindowButton", () => Close());
            WireButton("OpenSourceRepoButton", () => OpenExternalTarget(_offer.ApplicationSourceUrl));
            WireButton("OpenNoticesButton", () => OpenLocalFileOrUrl("THIRD-PARTY-NOTICES.md", $"{CorrespondingSourceOffer.CanonicalRepositoryUrl}/blob/main/THIRD-PARTY-NOTICES.md"));
            WireButton("OpenLicenseButton", () => OpenLocalFileOrUrl("LICENSE", CorrespondingSourceOffer.OfficialLicenseTextUrl));
            WireAsyncButton("CopySourceUrlButton", CopySourceUrlToClipboardAsync);
        }

        private void OnHeaderPointerPressed(object? sender, PointerPressedEventArgs e)
        {
            if (e.GetCurrentPoint(this).Properties.IsLeftButtonPressed)
            {
                BeginMoveDrag(e);
            }
        }

        private void OnWindowKeyDown(object? sender, KeyEventArgs e)
        {
            if (e.Key != Key.Escape)
            {
                return;
            }

            Close();
            e.Handled = true;
        }

        private void WireButton(string controlName, Action handler)
        {
            var button = this.FindControl<Button>(controlName);
            if (button != null)
            {
                button.Click += (_, _) => handler();
            }
        }

        private void WireAsyncButton(string controlName, Func<Task> handler)
        {
            var button = this.FindControl<Button>(controlName);
            if (button != null)
            {
                button.Click += async (_, _) => await handler();
            }
        }

        private async Task CopySourceUrlToClipboardAsync()
        {
            var clipboard = GetTopLevel(this)?.Clipboard;
            if (clipboard == null)
            {
                return;
            }

            await clipboard.SetTextAsync(_offer.ApplicationSourceUrl);
            SetTextBlockText("FeedbackText", "Enlace de código fuente copiado al portapapeles.");
        }

        private void OpenLocalFileOrUrl(string relativeFileName, string fallbackUrl)
        {
            var candidate = Path.Combine(AppContext.BaseDirectory, relativeFileName);
            var target = File.Exists(candidate) ? candidate : fallbackUrl;
            OpenExternalTarget(target);
        }

        private void OpenExternalTarget(string target)
        {
            try
            {
                Process.Start(new ProcessStartInfo
                {
                    FileName = target,
                    UseShellExecute = true
                });
            }
            catch (Exception ex)
            {
                SetTextBlockText("FeedbackText", $"No se pudo abrir automáticamente ({ex.GetType().Name}).");
            }
        }

        private void SetTextBlockText(string controlName, string value)
        {
            var block = this.FindControl<TextBlock>(controlName);
            if (block != null)
            {
                block.Text = value;
            }
        }

        private void SetSelectableText(string controlName, string value)
        {
            var block = this.FindControl<SelectableTextBlock>(controlName);
            if (block != null)
            {
                block.Text = value;
            }
        }
    }
}
