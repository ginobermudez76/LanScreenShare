using System;
using System.Reflection;

namespace LanScreenShare.Core.Licensing
{
    public sealed record CorrespondingSourceOffer
    {
        public const string SpdxLicenseId = "AGPL-3.0-only";
        public const string FullLicenseName = "GNU Affero General Public License v3.0 (AGPL-3.0-only)";
        public const string CanonicalRepositoryUrl = "https://github.com/ginobermudez76/LanScreenShare";
        public const string OfficialLicenseTextUrl = "https://www.gnu.org/licenses/agpl-3.0.html";
        public const string NativeSkiaReleaseUrl = "https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1";

        public required string DisplayVersion { get; init; }
        public required string SourceRevisionId { get; init; }
        public required string ApplicationSourceUrl { get; init; }

        public string ShortRevision =>
            SourceRevisionId.Length > 12 ? SourceRevisionId[..12] : SourceRevisionId;

        public static CorrespondingSourceOffer ForAssembly(Assembly assembly)
        {
            ArgumentNullException.ThrowIfNull(assembly);

            var infoAttr = assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>();
            if (!string.IsNullOrWhiteSpace(infoAttr?.InformationalVersion))
            {
                return FromInformationalVersion(infoAttr.InformationalVersion);
            }

            var asmVersion = assembly.GetName().Version?.ToString(3);
            return FromInformationalVersion(asmVersion);
        }

        public static CorrespondingSourceOffer FromInformationalVersion(string? informationalVersion)
        {
            var trimmed = informationalVersion?.Trim() ?? string.Empty;
            var (versionPart, revisionPart) = SplitVersionAndMetadata(trimmed);
            var displayVersion = NormalizeDisplayVersion(versionPart);
            var revisionId = ExtractHexCommitSha(revisionPart);

            return new CorrespondingSourceOffer
            {
                DisplayVersion = displayVersion,
                SourceRevisionId = revisionId,
                ApplicationSourceUrl = BuildApplicationSourceUrl(displayVersion, revisionId)
            };
        }

        private static (string Version, string Metadata) SplitVersionAndMetadata(string raw)
        {
            var plusIndex = raw.IndexOf('+');
            if (plusIndex < 0)
            {
                return (raw, string.Empty);
            }

            return (raw[..plusIndex], raw[(plusIndex + 1)..]);
        }

        private static string NormalizeDisplayVersion(string versionPart)
        {
            if (string.IsNullOrWhiteSpace(versionPart))
            {
                return "1.0.0";
            }

            return versionPart.Trim();
        }

        private static string ExtractHexCommitSha(string metadata)
        {
            if (string.IsNullOrWhiteSpace(metadata))
            {
                return string.Empty;
            }

            var token = ExtractFirstMetadataSegment(metadata.Trim());
            return IsValidHexRevision(token) ? token.ToLowerInvariant() : string.Empty;
        }

        private static bool IsValidHexRevision(string token)
        {
            if (!IsCommitHashLength(token.Length))
            {
                return false;
            }

            return IsAsciiHex(token);
        }

        private static bool IsCommitHashLength(int length) =>
            length >= 7 && length <= 64;

        private static string ExtractFirstMetadataSegment(string metadata)
        {
            var dotIndex = metadata.IndexOf('.');
            return dotIndex < 0 ? metadata : metadata[..dotIndex];
        }

        private static bool IsAsciiHex(string value)
        {
            foreach (var ch in value)
            {
                if (!Uri.IsHexDigit(ch))
                {
                    return false;
                }
            }

            return true;
        }

        private static string BuildApplicationSourceUrl(string displayVersion, string revisionId)
        {
            if (!string.IsNullOrEmpty(revisionId))
            {
                return $"{CanonicalRepositoryUrl}/tree/{revisionId}";
            }

            if (displayVersion != "0.0.0")
            {
                return $"{CanonicalRepositoryUrl}/releases/tag/v{displayVersion}";
            }

            return CanonicalRepositoryUrl;
        }
    }
}
