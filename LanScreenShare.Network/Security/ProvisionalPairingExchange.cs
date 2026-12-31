using System;
using System.IO;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using LanScreenShare.Core.Security;

namespace LanScreenShare.Network.Security;

/// <summary>
/// Certificados DER de ambos extremos, autenticados por la sesión mTLS.
/// </summary>
public sealed record PairingCertificates(byte[] HostDer, byte[] ViewerDer);

/// <summary>
/// Intercambio de emparejamiento provisional sobre el canal 5001 (ADR-001 Sección 5.1):
/// COMMIT → NONCE → REVEAL y, tras comparar el código, CONFIRM o ABORT del visor.
/// El código SAS nunca viaja por la red: cada extremo lo calcula por su cuenta.
/// </summary>
public static class ProvisionalPairingExchange
{
    public const string MessageType = "PROVISIONAL_PAIRING";
    public const string StageCommit = "COMMIT";
    public const string StageNonce = "NONCE";
    public const string StageReveal = "REVEAL";
    public const string StageConfirm = "CONFIRM";
    public const string StageAbort = "ABORT";

    // Los visores anteriores a este intercambio muestran ErrorMessage al recibir un tipo que no conocen.
    private const string OutdatedViewerMessage = "Actualiza LanScreenShare en este equipo para poder emparejarlo.";

    /// <summary>
    /// Lado anfitrión: devuelve true solo si el usuario local aprueba el código y el visor también lo confirma.
    /// </summary>
    public static async Task<bool> RunHostAsync(
        Stream stream,
        PairingCertificates certificates,
        Func<string, Task<bool>> approveSas,
        CancellationToken ct)
    {
        byte[] hostNonce = RandomNumberGenerator.GetBytes(CanonicalSasCalculator.NonceLength);
        byte[] commitment = PairingCommitment.Compute(certificates.HostDer, certificates.ViewerDer, hostNonce);
        await SessionHandshakeMessage.WriteAsync(stream, new SessionHandshakeMessage
        {
            Type = MessageType,
            PairingStage = StageCommit,
            PairingCommitment = Convert.ToHexString(commitment),
            ErrorMessage = OutdatedViewerMessage
        }, ct);

        byte[] viewerNonce = await ReadNonceAsync(stream, StageNonce, ct);
        await WriteStageAsync(stream, StageReveal, hostNonce, ct);

        if (!await approveSas(ComputeSas(certificates, hostNonce, viewerNonce)))
            return false;

        var decision = await SessionHandshakeMessage.ReadAsync(stream, ct);
        return IsStage(decision, StageConfirm);
    }

    /// <summary>
    /// Lado visor: verifica el compromiso del anfitrión y pide al usuario local que compare el código.
    /// </summary>
    public static async Task<bool> RunViewerAsync(
        Stream stream,
        SessionHandshakeMessage commit,
        PairingCertificates certificates,
        Func<string, Task<bool>> confirmSas,
        CancellationToken ct)
    {
        if (!IsStage(commit, StageCommit))
            throw new InvalidDataException("El anfitrión inició el emparejamiento con una etapa inesperada.");

        byte[] viewerNonce = RandomNumberGenerator.GetBytes(CanonicalSasCalculator.NonceLength);
        await WriteStageAsync(stream, StageNonce, viewerNonce, ct);
        byte[] hostNonce = await ReadNonceAsync(stream, StageReveal, ct);

        VerifyCommitment(commit, certificates, hostNonce);

        bool confirmed = await confirmSas(ComputeSas(certificates, hostNonce, viewerNonce));
        await WriteStageAsync(stream, confirmed ? StageConfirm : StageAbort, [], ct);
        return confirmed;
    }

    private static void VerifyCommitment(SessionHandshakeMessage commit, PairingCertificates certificates, byte[] hostNonce)
    {
        byte[] expected = PairingCommitment.Compute(certificates.HostDer, certificates.ViewerDer, hostNonce);
        if (!expected.AsSpan().SequenceEqual(DecodeHex(commit.PairingCommitment)))
            throw new InvalidDataException("El anfitrión cambió su nonce de emparejamiento: posible intermediario en la red.");
    }

    private static string ComputeSas(PairingCertificates certificates, byte[] hostNonce, byte[] viewerNonce)
    {
        var credentials = new PairingCredentials(certificates.HostDer, certificates.ViewerDer, hostNonce, viewerNonce);
        return CanonicalSasCalculator.ComputeSas(CanonicalSasCalculator.CurrentProtocolVersion, in credentials).FormattedCode;
    }

    private static Task WriteStageAsync(Stream stream, string stage, byte[] nonce, CancellationToken ct) =>
        SessionHandshakeMessage.WriteAsync(stream, new SessionHandshakeMessage
        {
            Type = MessageType,
            PairingStage = stage,
            PairingNonce = Convert.ToHexString(nonce)
        }, ct);

    private static async Task<byte[]> ReadNonceAsync(Stream stream, string stage, CancellationToken ct)
    {
        var message = await SessionHandshakeMessage.ReadAsync(stream, ct);
        if (!IsStage(message, stage))
            throw new InvalidDataException($"Se esperaba la etapa {stage} del emparejamiento.");

        byte[] nonce = DecodeHex(message.PairingNonce);
        return nonce.Length == CanonicalSasCalculator.NonceLength
            ? nonce
            : throw new InvalidDataException("Nonce de emparejamiento con longitud inválida.");
    }

    private static bool IsStage(SessionHandshakeMessage message, string stage) =>
        string.Equals(message.Type, MessageType, StringComparison.Ordinal)
        && string.Equals(message.PairingStage, stage, StringComparison.Ordinal);

    private static byte[] DecodeHex(string value)
    {
        try
        {
            return Convert.FromHexString(value);
        }
        catch (FormatException ex)
        {
            throw new InvalidDataException("Valor hexadecimal de emparejamiento inválido.", ex);
        }
    }
}
