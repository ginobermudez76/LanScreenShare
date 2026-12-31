using System;
using System.Buffers.Binary;
using System.Security.Cryptography;
using System.Text;

namespace LanScreenShare.Core.Security;

/// <summary>
/// Compromiso del anfitrión con su nonce antes de conocer el del visor (ADR-001 Sección 5.1).
/// Impide que un intermediario elija nonces hasta que coincidan los 6 dígitos del SAS.
/// </summary>
public static class PairingCommitment
{
    private static readonly byte[] CommitmentTag = Encoding.UTF8.GetBytes("LanScreenShare-Commit-v1");

    /// <summary>
    /// Calcula SHA-256(etiqueta || versión || SHA-256(certificado anfitrión) || SHA-256(certificado visor) || nonce anfitrión).
    /// </summary>
    public static byte[] Compute(
        ReadOnlySpan<byte> hostCertDer,
        ReadOnlySpan<byte> viewerCertDer,
        ReadOnlySpan<byte> hostNonce)
    {
        Span<byte> version = stackalloc byte[sizeof(uint)];
        BinaryPrimitives.WriteUInt32BigEndian(version, CanonicalSasCalculator.CurrentProtocolVersion);

        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        hash.AppendData(CommitmentTag);
        hash.AppendData(version);
        hash.AppendData(SHA256.HashData(hostCertDer));
        hash.AppendData(SHA256.HashData(viewerCertDer));
        hash.AppendData(hostNonce);
        return hash.GetHashAndReset();
    }
}
