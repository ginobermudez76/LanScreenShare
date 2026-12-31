using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using LanScreenShare.Core.Display;
using LanScreenShare.Core.Security;
using LanScreenShare.Network.Security;
using LanScreenShare.Network.Streaming;

namespace LanScreenShare.Tests;

[TestClass]
public sealed class ProvisionalPairingExchangeTests
{
    private static readonly PairingCertificates SampleCertificates = new(
        Encoding.ASCII.GetBytes("host-cert-der"),
        Encoding.ASCII.GetBytes("viewer-cert-der"));

    private sealed class PairingHarness : IDisposable
    {
        public required TcpStreamServer Server { get; init; }
        public required X509Certificate2 ViewerCertificate { get; init; }
        public required InMemoryPairedDeviceStore HostStore { get; init; }
        public required int Port { get; init; }
        public TcpStreamClient Client { get; } = new();
        public string? HostCode { get; private set; }
        public string? ViewerCode { get; private set; }

        public static async Task<PairingHarness> StartAsync(bool hostApproves, bool viewerConfirms)
        {
            using var hostIdentity = new TempIdentityStorage("lss-pair-host");
            using var viewerIdentity = new TempIdentityStorage("lss-pair-viewer");
            var hostCertificate = await hostIdentity.GetOrCreateIdentityCertificateAsync();
            var store = new InMemoryPairedDeviceStore();
            var harness = new PairingHarness
            {
                Server = new TcpStreamServer(
                    new SessionAuthority(store),
                    TlsConfigurationHelper.CreateServerOptions(hostCertificate, store, (_, _) => true),
                    store),
                ViewerCertificate = await viewerIdentity.GetOrCreateIdentityCertificateAsync(),
                HostStore = store,
                Port = GetFreeTcpPort()
            };
            harness.Server.PairingApprovalCallback = (_, _, code) =>
            {
                harness.HostCode = code;
                return Task.FromResult(hostApproves);
            };
            harness.Client.PairingConfirmationCallback = (_, _, code) =>
            {
                harness.ViewerCode = code;
                return Task.FromResult(viewerConfirms);
            };
            await harness.Server.StartAsync(harness.Port);
            return harness;
        }

        public Task ConnectAsync(string? invitationToken = null) =>
            Client.ConnectAsync(new StreamClientConnectionOptions(
                "127.0.0.1",
                Port,
                TlsConfigurationHelper.CreateClientOptions(ViewerCertificate, "LanScreenShareHost", null, (_, _) => true),
                invitationToken));

        public Task<bool> IsViewerPairedAsync() =>
            HostStore.IsDevicePairedAsync(TlsConfigurationHelper.ComputeFingerprint(ViewerCertificate));

        public void Dispose()
        {
            Client.Dispose();
            Server.Dispose();
        }
    }

    private static int GetFreeTcpPort()
    {
        using var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        return ((IPEndPoint)listener.LocalEndpoint).Port;
    }

    private static async Task<(TcpClient Host, TcpClient Viewer)> ConnectLoopbackAsync()
    {
        using var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        var viewer = new TcpClient();
        var accept = listener.AcceptTcpClientAsync();
        await viewer.ConnectAsync((IPEndPoint)listener.LocalEndpoint);
        return (await accept, viewer);
    }

    [TestMethod]
    public void Commitment_MatchesTheVectorSharedWithRust()
    {
        byte[] nonce = Enumerable.Repeat((byte)0x11, CanonicalSasCalculator.NonceLength).ToArray();

        byte[] commitment = PairingCommitment.Compute(SampleCertificates.HostDer, SampleCertificates.ViewerDer, nonce);

        Assert.AreEqual(
            "C01AC6ECC0150F99332DB00437A26883BD30C78082DF85871DAFB25E8AE96A59",
            Convert.ToHexString(commitment));
    }

    [TestMethod]
    public async Task Pairing_WhenBothUsersAccept_ShowsTheSameCodeAndOpensTheSession()
    {
        using var harness = await PairingHarness.StartAsync(hostApproves: true, viewerConfirms: true);

        await harness.ConnectAsync();

        Assert.IsNotNull(harness.HostCode);
        Assert.AreEqual(harness.HostCode, harness.ViewerCode);
        Assert.AreEqual("SESSION_OK", harness.Client.ActiveSessionHandshake!.Type);
        Assert.IsTrue(await harness.IsViewerPairedAsync());
    }

    [TestMethod]
    [DataRow(true, false)]
    [DataRow(false, true)]
    public async Task Pairing_WhenEitherUserRejects_DoesNotTrustTheViewer(bool hostApproves, bool viewerConfirms)
    {
        using var harness = await PairingHarness.StartAsync(hostApproves, viewerConfirms);

        // Según quién cierre antes, el visor ve el rechazo o el corte de la conexión.
        bool connected = await TryConnectAsync(harness);

        Assert.IsFalse(connected);
        Assert.IsFalse(await harness.IsViewerPairedAsync());
    }

    private static async Task<bool> TryConnectAsync(PairingHarness harness)
    {
        try
        {
            await harness.ConnectAsync();
            return true;
        }
        catch (Exception ex) when (ex is InvalidOperationException or IOException)
        {
            return false;
        }
    }

    [TestMethod]
    public async Task Pairing_WhenTheViewerCannotShowTheCode_IsRefused()
    {
        using var harness = await PairingHarness.StartAsync(hostApproves: true, viewerConfirms: true);
        harness.Client.PairingConfirmationCallback = null;

        await Assert.ThrowsExceptionAsync<InvalidOperationException>(() => harness.ConnectAsync());

        Assert.IsNull(harness.HostCode);
        Assert.IsFalse(await harness.IsViewerPairedAsync());
    }

    [TestMethod]
    public async Task Pairing_WithAProjectionInvitation_ReadsTheClaimFirst()
    {
        using var harness = await PairingHarness.StartAsync(hostApproves: true, viewerConfirms: true);
        var invitations = new ProjectionInvitationStore();
        harness.Server.ProjectionInvitationStore = invitations;
        harness.Server.RequireProjectionInvitation = true;
        var invitation = invitations.IssueInvitation(new ProjectionInvitationRequest
        {
            TargetFingerprint = TlsConfigurationHelper.ComputeFingerprint(harness.ViewerCertificate)
        });

        await harness.ConnectAsync(invitation.TokenId);

        Assert.AreEqual(harness.HostCode, harness.ViewerCode);
        Assert.IsTrue(await harness.IsViewerPairedAsync());
    }

    [TestMethod]
    public async Task Viewer_WhenTheHostChangesItsNonce_StopsBeforeShowingACode()
    {
        var (host, viewer) = await ConnectLoopbackAsync();
        using (host)
        using (viewer)
        {
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
            byte[] committed = new byte[CanonicalSasCalculator.NonceLength];
            var commit = new SessionHandshakeMessage
            {
                Type = ProvisionalPairingExchange.MessageType,
                PairingStage = ProvisionalPairingExchange.StageCommit,
                PairingCommitment = Convert.ToHexString(
                    PairingCommitment.Compute(SampleCertificates.HostDer, SampleCertificates.ViewerDer, committed))
            };
            bool codeShown = false;
            var viewerTask = ProvisionalPairingExchange.RunViewerAsync(
                viewer.GetStream(),
                commit,
                SampleCertificates,
                _ => Task.FromResult(codeShown = true),
                cts.Token);

            await SessionHandshakeMessage.ReadAsync(host.GetStream(), cts.Token);
            await SessionHandshakeMessage.WriteAsync(host.GetStream(), new SessionHandshakeMessage
            {
                Type = ProvisionalPairingExchange.MessageType,
                PairingStage = ProvisionalPairingExchange.StageReveal,
                PairingNonce = new string('3', CanonicalSasCalculator.NonceLength * 2)
            }, cts.Token);

            await Assert.ThrowsExceptionAsync<InvalidDataException>(() => viewerTask);
            Assert.IsFalse(codeShown);
        }
    }

    [TestMethod]
    [DataRow("NONCE", "zz")]
    [DataRow("NONCE", "ABCD")]
    [DataRow("CONFIRM", "")]
    public async Task Host_WhenTheViewerBreaksTheExchange_StopsBeforeShowingACode(string stage, string nonce)
    {
        var (host, viewer) = await ConnectLoopbackAsync();
        using (host)
        using (viewer)
        {
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
            bool codeShown = false;
            await SessionHandshakeMessage.WriteAsync(viewer.GetStream(), new SessionHandshakeMessage
            {
                Type = ProvisionalPairingExchange.MessageType,
                PairingStage = stage,
                PairingNonce = nonce
            }, cts.Token);

            await Assert.ThrowsExceptionAsync<InvalidDataException>(() => ProvisionalPairingExchange.RunHostAsync(
                host.GetStream(),
                SampleCertificates,
                _ => Task.FromResult(codeShown = true),
                cts.Token));
            Assert.IsFalse(codeShown);
        }
    }
}
