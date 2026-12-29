using System;
using System.Linq;
using System.Reflection;

namespace LanScreenShare.Core.Licensing
{
    public sealed record CorrespondingSourceOffer
    {
        public const string SpdxLicenseId = "AGPL-3.0-only";
        public const string FullLicenseName = "GNU Affero General Public License v3.0 (AGPL-3.0-only)";
        private const string GitHubHost = "github.com";
        private const string RepositoryPath = "ginobermudez76/LanScreenShare";
        private const string GnuHost = "www.gnu.org";

        public static string CanonicalRepositoryUrl { get; } =
            new HttpsEndpoint(GitHubHost, RepositoryPath).ToAbsoluteUrl();

        public static string OfficialLicenseTextUrl { get; } =
            new HttpsEndpoint(GnuHost, "licenses/agpl-3.0.html").ToAbsoluteUrl();

        public static string NativeSkiaReleaseUrl { get; } =
            new HttpsEndpoint(GitHubHost, $"{RepositoryPath}/releases/tag/skia-nodng-4.152.1-r1").ToAbsoluteUrl();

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
            var parsed = VersionTokens.Parse(informationalVersion);
            return parsed.ToOffer();
        }

        private readonly record struct HttpsEndpoint(string Host, string Path)
        {
            public string ToAbsoluteUrl() =>
                new UriBuilder(Uri.UriSchemeHttps, Host, -1, Path).Uri.AbsoluteUri.TrimEnd('/');
        }

        private readonly record struct VersionTokens(string DisplayVersion, string RevisionId)
        {
            public static VersionTokens Parse(string? rawInput)
            {
                var trimmed = rawInput?.Trim() ?? string.Empty;
                var plusIndex = trimmed.IndexOf('+');
                var versionPart = plusIndex < 0 ? trimmed : trimmed[..plusIndex];
                var metadataPart = plusIndex < 0 ? string.Empty : trimmed[(plusIndex + 1)..];

                var displayVersion = string.IsNullOrWhiteSpace(versionPart)
                    ? "1.0.0"
                    : versionPart.Trim();

                return new VersionTokens(displayVersion, ParseHexRevision(metadataPart));
            }

            public CorrespondingSourceOffer ToOffer() =>
                new()
                {
                    DisplayVersion = DisplayVersion,
                    SourceRevisionId = RevisionId,
                    ApplicationSourceUrl = ResolveSourceUrl()
                };

            private string ResolveSourceUrl()
            {
                if (!string.IsNullOrEmpty(RevisionId))
                {
                    return $"{CanonicalRepositoryUrl}/tree/{RevisionId}";
                }

                if (DisplayVersion != "0.0.0")
                {
                    return $"{CanonicalRepositoryUrl}/releases/tag/v{DisplayVersion}";
                }

                return CanonicalRepositoryUrl;
            }

            private static string ParseHexRevision(string metadata)
            {
                if (string.IsNullOrWhiteSpace(metadata))
                {
                    return string.Empty;
                }

                var trimmed = metadata.Trim();
                var dotIndex = trimmed.IndexOf('.');
                var candidate = dotIndex < 0 ? trimmed : trimmed[..dotIndex];
                return IsValidHexCommit(candidate) ? candidate.ToLowerInvariant() : string.Empty;
            }

            private static bool IsValidHexCommit(string candidate) =>
                IsValidCommitLength(candidate.Length) && candidate.All(Uri.IsHexDigit);

            private static bool IsValidCommitLength(int length) =>
                length >= 7 && length <= 64;
        }
    }
}
