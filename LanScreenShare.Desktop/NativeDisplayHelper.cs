using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using LanScreenShare.Core.Display;

namespace LanScreenShare.Desktop
{
    internal static partial class NativeDisplayHelper
    {
        private const int EnumCurrentSettings = -1;
        private const int DefaultRefreshRateHz = 60;

        internal readonly record struct RawPhysicalDisplayMetrics(
            uint Width,
            uint Height,
            uint DisplayFrequencyHz);

        internal readonly record struct PhysicalDisplayProbe(
            bool IsWindows,
            Func<RawPhysicalDisplayMetrics?> QueryMetrics);

        public static VirtualDisplayMode? TryGetPrimaryPhysicalDisplayMode() =>
            ResolvePhysicalDisplayMode(new PhysicalDisplayProbe(
                OperatingSystem.IsWindows(),
                QueryWindowsPrimaryDisplayMetrics));

        internal static VirtualDisplayMode? ResolvePhysicalDisplayMode(PhysicalDisplayProbe probe)
        {
            if (!probe.IsWindows)
                return null;

            return probe.QueryMetrics() is { } metrics
                ? NormalizePhysicalDisplayMode(metrics)
                : null;
        }

        internal static VirtualDisplayMode? NormalizePhysicalDisplayMode(RawPhysicalDisplayMetrics metrics)
        {
            int rawHz = (int)metrics.DisplayFrequencyHz;
            int refreshHz = rawHz > 1
                ? Math.Clamp(rawHz, VirtualDisplayModeValidator.MinRefreshRateHz, VirtualDisplayModeValidator.MaxRefreshRateHz)
                : DefaultRefreshRateHz;

            var mode = new VirtualDisplayMode((int)metrics.Width, (int)metrics.Height, refreshHz);
            return VirtualDisplayModeValidator.IsSupported(in mode) ? mode : null;
        }

        private static RawPhysicalDisplayMetrics? QueryWindowsPrimaryDisplayMetrics()
        {
            var devMode = new DevModeW
            {
                dmSize = (ushort)Marshal.SizeOf<DevModeW>()
            };

            if (!EnumDisplaySettingsW(null, EnumCurrentSettings, ref devMode))
                return null;

            return new RawPhysicalDisplayMetrics(
                devMode.dmPelsWidth,
                devMode.dmPelsHeight,
                devMode.dmDisplayFrequency);
        }

        [LibraryImport("user32.dll", EntryPoint = "EnumDisplaySettingsW", StringMarshalling = StringMarshalling.Utf16)]
        [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static partial bool EnumDisplaySettingsW(
            string? lpszDeviceName,
            int iModeNum,
            ref DevModeW lpDevMode);

        [InlineArray(32)]
        internal struct Utf16Buffer32
        {
            public ushort Element0;
        }

        [StructLayout(LayoutKind.Sequential)]
        internal struct DevModeW
        {
            public Utf16Buffer32 dmDeviceName;
            public ushort dmSpecVersion;
            public ushort dmDriverVersion;
            public ushort dmSize;
            public ushort dmDriverExtra;
            public uint dmFields;
            public int dmPositionX;
            public int dmPositionY;
            public uint dmDisplayOrientation;
            public uint dmDisplayFixedOutput;
            public short dmColor;
            public short dmDuplex;
            public short dmYResolution;
            public short dmTTOption;
            public short dmCollate;
            public Utf16Buffer32 dmFormName;
            public ushort dmLogPixels;
            public uint dmBitsPerPel;
            public uint dmPelsWidth;
            public uint dmPelsHeight;
            public uint dmDisplayFlags;
            public uint dmDisplayFrequency;
            public uint dmICMMethod;
            public uint dmICMIntent;
            public uint dmMediaType;
            public uint dmDitherType;
            public uint dmReserved1;
            public uint dmReserved2;
            public uint dmPanningWidth;
            public uint dmPanningHeight;
        }
    }
}
