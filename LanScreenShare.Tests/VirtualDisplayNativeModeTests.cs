using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using LanScreenShare.Core.Display;
using LanScreenShare.Desktop;
using LanScreenShare.Media.Display;
using LanScreenShare.Network.Security;

namespace LanScreenShare.Tests
{
    [TestClass]
    public class VirtualDisplayNativeModeTests
    {
        private sealed record ModeSelectionScenario(
            IReadOnlyList<VirtualDisplayMode> SupportedModes,
            VirtualDisplayMode? Preferred,
            VirtualDisplayMode? NativeMode,
            VirtualDisplayMode? Expected);

        private sealed class DirectModeCcdAdapter : ICcdPlatformAdapter
        {
            public bool DirectModeResult { get; set; }
            public int DirectModeCalls { get; private set; }
            public int SuppliedConfigCalls { get; private set; }

            public bool TryQueryActiveDisplayPaths(out IReadOnlyList<DisplayPathSnapshot> paths)
            {
                paths = [new DisplayPathSnapshot { DeviceName = @"\\.\DISPLAY2", Width = 1280, Height = 720 }];
                return true;
            }

            public bool ApplyExtendTopology() => true;

            public bool ApplySuppliedConfig(IReadOnlyList<DisplayPathSnapshot> paths)
            {
                SuppliedConfigCalls++;
                return true;
            }

            public bool TryApplyDisplayMode(string? deviceName, VirtualDisplayMode mode)
            {
                DirectModeCalls++;
                return DirectModeResult;
            }
        }

        [TestMethod]
        public void SelectBestSupportedMode_ResolvesNativePreferredAndFallbackRules()
        {
            var fhd60 = new VirtualDisplayMode(1920, 1080, 60);
            var hdPlus75 = new VirtualDisplayMode(1366, 768, 75);
            var qhd60 = new VirtualDisplayMode(2560, 1440, 60);
            var hd900 = new VirtualDisplayMode(1600, 900, 60);
            var hd720 = new VirtualDisplayMode(1280, 720, 60);

            ModeSelectionScenario[] scenarios =
            [
                new([fhd60, qhd60, hd900, hd720], null, fhd60, fhd60),
                new([hdPlus75, fhd60, qhd60], null, hdPlus75, hdPlus75),
                new([fhd60, qhd60, hd900], hd900, fhd60, hd900),
                new([fhd60, qhd60, hd720], null, null, qhd60),
                new([fhd60, hd900], null, new VirtualDisplayMode(8000, 4500, 240), fhd60),
                new([], null, fhd60, fhd60)
            ];

            foreach (var scenario in scenarios)
            {
                var actual = VirtualDisplayModeValidator.SelectBestSupportedMode(
                    scenario.SupportedModes,
                    scenario.Preferred,
                    scenario.NativeMode);
                Assert.AreEqual(scenario.Expected, actual);
            }
        }

        [TestMethod]
        public void DisplayCapabilitiesDto_JsonSerialization_PreservesAndHandlesMissingNativeMode()
        {
            var dto = new DisplayCapabilitiesDto
            {
                DeviceName = "Receiver-PC",
                NativeMode = new VirtualDisplayMode(1920, 1080, 75),
                SupportedModes =
                [
                    new VirtualDisplayMode(1920, 1080, 75),
                    new VirtualDisplayMode(2560, 1440, 60)
                ],
                DpiScaleFactor = 1.25
            };

            var roundTrip = JsonSerializer.Deserialize<DisplayCapabilitiesDto>(JsonSerializer.Serialize(dto));
            const string legacyJson = """
                {
                  "SupportedModes": [
                    { "Width": 1920, "Height": 1080, "RefreshRateHz": 60 },
                    { "Width": 2560, "Height": 1440, "RefreshRateHz": 60 }
                  ],
                  "DpiScaleFactor": 1.0,
                  "DeviceName": "Legacy-Receiver"
                }
                """;
            var legacy = JsonSerializer.Deserialize<DisplayCapabilitiesDto>(legacyJson);

            Assert.AreEqual((dto.NativeMode, 2), (roundTrip?.NativeMode, roundTrip?.SupportedModes.Count ?? 0));
            Assert.AreEqual(((VirtualDisplayMode?)null, 2), (legacy?.NativeMode, legacy?.SupportedModes.Count ?? 0));
        }

        [TestMethod]
        public void NativeDisplayHelper_ResolvesClampsAndValidatesPhysicalMetrics()
        {
            int devModeSize = Marshal.SizeOf<NativeDisplayHelper.DevModeW>();
            var nonWindows = NativeDisplayHelper.ResolvePhysicalDisplayMode(
                new NativeDisplayHelper.PhysicalDisplayProbe(false, () => new NativeDisplayHelper.RawPhysicalDisplayMetrics(1920, 1080, 60)));
            var queryFailed = NativeDisplayHelper.ResolvePhysicalDisplayMode(
                new NativeDisplayHelper.PhysicalDisplayProbe(true, () => null));
            var defaultHz = NativeDisplayHelper.ResolvePhysicalDisplayMode(
                new NativeDisplayHelper.PhysicalDisplayProbe(true, () => new NativeDisplayHelper.RawPhysicalDisplayMetrics(1920, 1080, 1)));
            var clampedHz = NativeDisplayHelper.NormalizePhysicalDisplayMode(
                new NativeDisplayHelper.RawPhysicalDisplayMetrics(2560, 1440, 240));
            var unsupportedSize = NativeDisplayHelper.NormalizePhysicalDisplayMode(
                new NativeDisplayHelper.RawPhysicalDisplayMetrics(320, 200, 60));

            _ = NativeDisplayHelper.TryGetPrimaryPhysicalDisplayMode();

            Assert.AreEqual((220, (VirtualDisplayMode?)null, (VirtualDisplayMode?)null), (devModeSize, nonWindows, queryFailed));
            Assert.AreEqual(
                (new VirtualDisplayMode(1920, 1080, 60), new VirtualDisplayMode(2560, 1440, 120), (VirtualDisplayMode?)null),
                (defaultHz, clampedHz, unsupportedSize));
        }

        [TestMethod]
        public void TopologyTargetModeResolution_MatchesClosestRefreshAndBuildsUpdatedPaths()
        {
            var adapter = new WindowsDisplayTopologyManager.Luid { LowPart = 1, HighPart = 2 };
            var otherAdapter = new WindowsDisplayTopologyManager.Luid { LowPart = 9, HighPart = 9 };
            WindowsDisplayTopologyManager.DisplayConfigModeInfo[] modes =
            [
                new() { InfoType = WindowsDisplayTopologyManager.DisplayConfigModeInfoTypeSource, Id = 7, AdapterId = adapter },
                BuildTargetMode(new WindowsDisplayTopologyManager.TargetModeQuery(adapter, 7, new VirtualDisplayMode(1920, 1080, 60))),
                BuildTargetMode(new WindowsDisplayTopologyManager.TargetModeQuery(adapter, 7, new VirtualDisplayMode(2560, 1440, 60))),
                BuildTargetMode(new WindowsDisplayTopologyManager.TargetModeQuery(adapter, 7, new VirtualDisplayMode(2560, 1440, 144))),
                BuildTargetMode(new WindowsDisplayTopologyManager.TargetModeQuery(otherAdapter, 7, new VirtualDisplayMode(2560, 1440, 120))),
                BuildTargetMode(new WindowsDisplayTopologyManager.TargetModeQuery(adapter, 8, new VirtualDisplayMode(2560, 1440, 120)))
            ];

            int closestIdx = WindowsDisplayTopologyManager.FindTargetModeIndex(
                modes,
                new WindowsDisplayTopologyManager.TargetModeQuery(adapter, 7, new VirtualDisplayMode(2560, 1440, 120)));
            int missingIdx = WindowsDisplayTopologyManager.FindTargetModeIndex(
                modes,
                new WindowsDisplayTopologyManager.TargetModeQuery(adapter, 7, new VirtualDisplayMode(1366, 768, 60)));

            WindowsDisplayTopologyManager.DisplayConfigPathInfo[] paths =
            [
                BuildActivePath(new WindowsDisplayTopologyManager.TargetModeQuery(adapter, 8, VirtualDisplayMode.Default)),
                BuildActivePath(new WindowsDisplayTopologyManager.TargetModeQuery(adapter, 7, VirtualDisplayMode.Default))
            ];
            paths[0].SourceInfo.Id = 0;
            paths[1].SourceInfo.Id = 1;

            var db = new WindowsDisplayTopologyManager.CcdDatabaseSnapshot(paths, modes);
            var updatedNamed = WindowsDisplayTopologyManager.TryBuildUpdatedActivePaths(
                new WindowsDisplayTopologyManager.ActivePathUpdateRequest(
                    db,
                    @"\\.\DISPLAY_V1",
                    new VirtualDisplayMode(2560, 1440, 120),
                    (_, srcId) => srcId == 1 ? @"\\.\DISPLAY_V1" : @"\\.\DISPLAY1"));
            var updatedFallback = WindowsDisplayTopologyManager.TryBuildUpdatedActivePaths(
                new WindowsDisplayTopologyManager.ActivePathUpdateRequest(
                    db,
                    null,
                    new VirtualDisplayMode(1920, 1080, 60),
                    (_, _) => null));
            var emptyActive = WindowsDisplayTopologyManager.TryBuildUpdatedActivePaths(
                new WindowsDisplayTopologyManager.ActivePathUpdateRequest(
                    new WindowsDisplayTopologyManager.CcdDatabaseSnapshot([], modes),
                    null,
                    VirtualDisplayMode.Default,
                    (_, _) => null));

            Assert.AreEqual((3, -1), (closestIdx, missingIdx));
            Assert.AreEqual((3u, 144_000u, 1u), (updatedNamed![1].TargetInfo.ModeInfoIdx, updatedNamed[1].TargetInfo.RefreshRateNumerator, updatedFallback![1].TargetInfo.ModeInfoIdx));
            Assert.IsNull(emptyActive);
        }

        [TestMethod]
        public void ApplyExtendTopology_PrefersDirectCcdModeAndHandlesUnsupportedModesSafely()
        {
            var ccd = new DirectModeCcdAdapter { DirectModeResult = true };
            var manager = new WindowsDisplayTopologyManager(ccd);

            bool invalidModeOk = manager.ApplyExtendTopology(@"\\.\DISPLAY2", new VirtualDisplayMode(100, 100, 60));
            bool directApplied = manager.ApplyExtendTopology(@"\\.\DISPLAY2", new VirtualDisplayMode(1920, 1080, 75));
            ccd.DirectModeResult = false;
            bool fallbackApplied = manager.ApplyExtendTopology(@"\\.\DISPLAY2", new VirtualDisplayMode(1920, 1080, 75));

            bool win32InvalidRejected = false;
            bool win32UnmatchedRejected = false;
            if (OperatingSystem.IsWindows())
            {
                var win32Adapter = new WindowsDisplayTopologyManager.Win32CcdAdapter();
                win32InvalidRejected = !win32Adapter.TryApplyDisplayMode(null, new VirtualDisplayMode(100, 100, 60));
                win32UnmatchedRejected = !win32Adapter.TryApplyDisplayMode(@"\\.\DISPLAY_NONE", new VirtualDisplayMode(3839, 2159, 119));
            }
            else
            {
                win32InvalidRejected = true;
                win32UnmatchedRejected = true;
            }

            Assert.AreEqual((true, true, true), (invalidModeOk, directApplied, fallbackApplied));
            Assert.AreEqual((2, 1), (ccd.DirectModeCalls, ccd.SuppliedConfigCalls));
            Assert.AreEqual((true, true), (win32InvalidRejected, win32UnmatchedRejected));
        }

        private static WindowsDisplayTopologyManager.DisplayConfigModeInfo BuildTargetMode(
            WindowsDisplayTopologyManager.TargetModeQuery spec) =>
            new()
            {
                InfoType = WindowsDisplayTopologyManager.DisplayConfigModeInfoTypeTarget,
                Id = spec.TargetId,
                AdapterId = spec.AdapterId,
                TargetVSyncNumerator = (uint)spec.DesiredMode.RefreshRateHz * 1000,
                TargetVSyncDenominator = 1000,
                TargetActiveWidth = (uint)spec.DesiredMode.Width,
                TargetActiveHeight = (uint)spec.DesiredMode.Height
            };

        private static WindowsDisplayTopologyManager.DisplayConfigPathInfo BuildActivePath(
            WindowsDisplayTopologyManager.TargetModeQuery spec) =>
            new()
            {
                Flags = 1,
                SourceInfo = new WindowsDisplayTopologyManager.DisplayConfigPathSourceInfo
                {
                    AdapterId = spec.AdapterId
                },
                TargetInfo = new WindowsDisplayTopologyManager.DisplayConfigPathTargetInfo
                {
                    AdapterId = spec.AdapterId,
                    Id = spec.TargetId
                }
            };
    }
}
