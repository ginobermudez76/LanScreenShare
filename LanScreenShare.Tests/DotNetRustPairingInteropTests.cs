using System.Collections.Concurrent;
using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Text.RegularExpressions;
using LanScreenShare.Core.Security;
using LanScreenShare.Network.Security;
using LanScreenShare.Network.Streaming;

namespace LanScreenShare.Tests;

/// <summary>
/// Empareja el anfitrión .NET real con el visor Rust que usa la app Flutter, ejecutado con cargo en otro proceso.
/// Solo se ejecuta si LSS_INTEROP_REPO contiene la ruta del repositorio (ver el trabajo pairing-interop de ci.yml).
/// </summary>
[TestClass]
public sealed class DotNetRustPairingInteropTests
{
    private const string RustViewerTest = "pairing::service::tests::pairs_with_the_dotnet_host";
    private static readonly TimeSpan ViewerTimeout = TimeSpan.FromMinutes(5);

    // El visor cancela el primer código, el anfitrión rechaza el segundo y ambos aceptan el tercero.
    private static readonly bool[] HostDecisions = [true, false, true];

    [TestMethod]
    [TestCategory("Interop")]
    public async Task RustViewer_PairsWithTheDotNetHost_OnlyWhenBothUsersAccept()
    {
        string? repository = Environment.GetEnvironmentVariable("LSS_INTEROP_REPO");
        if (string.IsNullOrEmpty(repository))
            Assert.Inconclusive("LSS_INTEROP_REPO no está definida.");

        using var identity = new TempIdentityStorage("lss-interop-host");
        var certificate = await identity.GetOrCreateIdentityCertificateAsync();
        var store = new InMemoryPairedDeviceStore();
        var hostCodes = new ConcurrentQueue<string>();
        var trustedBeforeEachCode = new ConcurrentQueue<int>();
        using var server = new TcpStreamServer(
            new SessionAuthority(store),
            TlsConfigurationHelper.CreateServerOptions(certificate, store, (_, _) => true),
            store);
        server.PairingApprovalCallback = async (_, _, code) =>
        {
            trustedBeforeEachCode.Enqueue((await store.GetAllPairedDevicesAsync()).Count);
            hostCodes.Enqueue(code);
            return HostDecisions[hostCodes.Count - 1];
        };
        int port = GetFreeTcpPort();
        await server.StartAsync(port);

        string output = await RunRustViewerAsync(repository, port);

        string[] viewerCodes = [.. Regex.Matches(output, @"viewer-code=(\d{3}-\d{3})").Select(match => match.Groups[1].Value)];
        CollectionAssert.AreEqual(viewerCodes, hostCodes.ToArray(), output);
        CollectionAssert.AreEqual(new[] { 0, 0, 0 }, trustedBeforeEachCode.ToArray());
        Assert.AreEqual(1, (await store.GetAllPairedDevicesAsync()).Count);
    }

    private static int GetFreeTcpPort()
    {
        using var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        return ((IPEndPoint)listener.LocalEndpoint).Port;
    }

    private static async Task<string> RunRustViewerAsync(string repository, int port)
    {
        var startInfo = new ProcessStartInfo("cargo")
        {
            WorkingDirectory = repository,
            RedirectStandardOutput = true,
            RedirectStandardError = true
        };
        string[] arguments =
            ["test", "--locked", "-p", "ffi_bridge", "--lib", "--", "--ignored", "--exact", RustViewerTest, "--nocapture"];
        foreach (string argument in arguments)
            startInfo.ArgumentList.Add(argument);
        startInfo.Environment["LSS_INTEROP_HOST_PORT"] = port.ToString();

        using var viewer = Process.Start(startInfo)!;
        using var timeout = new CancellationTokenSource(ViewerTimeout);
        try
        {
            var output = viewer.StandardOutput.ReadToEndAsync(timeout.Token);
            var errors = viewer.StandardError.ReadToEndAsync(timeout.Token);
            await viewer.WaitForExitAsync(timeout.Token);
            string transcript = await output + await errors;
            Assert.AreEqual(0, viewer.ExitCode, transcript);
            return transcript;
        }
        catch (OperationCanceledException)
        {
            viewer.Kill(entireProcessTree: true);
            throw;
        }
    }
}
