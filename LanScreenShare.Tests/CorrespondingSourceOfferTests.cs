using System;
using System.Reflection;
using System.Reflection.Emit;
using LanScreenShare.Core.Licensing;

namespace LanScreenShare.Tests
{
    [TestClass]
    public sealed class CorrespondingSourceOfferTests
    {
        [TestMethod]
        public void FromInformationalVersion_WithFullCommitSha_BuildsTreeUrlAndShortRevision()
        {
            const string sha = "C3227B5806430C16E79EE4345376CE0AB48F37FB";
            var offer = CorrespondingSourceOffer.FromInformationalVersion($"1.2.3+{sha}");

            Assert.AreEqual("1.2.3", offer.DisplayVersion);
            Assert.AreEqual(sha.ToLowerInvariant(), offer.SourceRevisionId);
            Assert.AreEqual("c3227b580643", offer.ShortRevision);
            Assert.AreEqual(
                $"https://github.com/ginobermudez76/LanScreenShare/tree/{sha.ToLowerInvariant()}",
                offer.ApplicationSourceUrl);
            Assert.AreEqual(
                "https://www.gnu.org/licenses/agpl-3.0.html",
                CorrespondingSourceOffer.OfficialLicenseTextUrl);
            Assert.AreEqual(
                "https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1",
                CorrespondingSourceOffer.NativeSkiaReleaseUrl);
        }

        [TestMethod]
        public void FromInformationalVersion_WithDottedBuildMetadata_ExtractsLeadingHexSha()
        {
            var offer = CorrespondingSourceOffer.FromInformationalVersion("1.0.0+abcdef1234.win-x64");

            Assert.AreEqual("1.0.0", offer.DisplayVersion);
            Assert.AreEqual("abcdef1234", offer.SourceRevisionId);
            Assert.AreEqual("abcdef1234", offer.ShortRevision);
            Assert.AreEqual(
                "https://github.com/ginobermudez76/LanScreenShare/tree/abcdef1234",
                offer.ApplicationSourceUrl);
        }

        [TestMethod]
        public void FromInformationalVersion_WithoutCommitMetadata_FallsBackToVersionTagUrl()
        {
            var offer = CorrespondingSourceOffer.FromInformationalVersion("2.0.1");

            Assert.AreEqual("2.0.1", offer.DisplayVersion);
            Assert.AreEqual(string.Empty, offer.SourceRevisionId);
            Assert.AreEqual(string.Empty, offer.ShortRevision);
            Assert.AreEqual(
                "https://github.com/ginobermudez76/LanScreenShare/releases/tag/v2.0.1",
                offer.ApplicationSourceUrl);
        }

        [TestMethod]
        public void FromInformationalVersion_WithNonHexOrShortMetadata_IgnoresInvalidRevision()
        {
            var nonHex = CorrespondingSourceOffer.FromInformationalVersion("1.0.0+build-local_xyz");
            var tooShort = CorrespondingSourceOffer.FromInformationalVersion("1.0.0+abc12");
            var zeroVersion = CorrespondingSourceOffer.FromInformationalVersion("0.0.0+");
            var blank = CorrespondingSourceOffer.FromInformationalVersion("   ");

            Assert.AreEqual(string.Empty, nonHex.SourceRevisionId);
            Assert.AreEqual(
                "https://github.com/ginobermudez76/LanScreenShare/releases/tag/v1.0.0",
                nonHex.ApplicationSourceUrl);
            Assert.AreEqual(string.Empty, tooShort.SourceRevisionId);
            Assert.AreEqual(CorrespondingSourceOffer.CanonicalRepositoryUrl, zeroVersion.ApplicationSourceUrl);
            Assert.AreEqual("1.0.0", blank.DisplayVersion);
        }

        [TestMethod]
        public void ForAssembly_ResolvesCurrentAssemblyAndFallbackDynamicAssembly()
        {
            Assert.ThrowsException<ArgumentNullException>(() => CorrespondingSourceOffer.ForAssembly(null!));

            var realOffer = CorrespondingSourceOffer.ForAssembly(typeof(CorrespondingSourceOffer).Assembly);
            Assert.IsFalse(string.IsNullOrWhiteSpace(realOffer.DisplayVersion));
            Assert.IsTrue(realOffer.ApplicationSourceUrl.StartsWith(
                CorrespondingSourceOffer.CanonicalRepositoryUrl,
                StringComparison.Ordinal));

            var asmName = new AssemblyName("DynamicNoInfoAttrTest")
            {
                Version = new Version(3, 4, 5, 0)
            };
            var dynAsm = AssemblyBuilder.DefineDynamicAssembly(asmName, AssemblyBuilderAccess.Run);
            var fallbackOffer = CorrespondingSourceOffer.ForAssembly(dynAsm);

            Assert.AreEqual("3.4.5", fallbackOffer.DisplayVersion);
            Assert.AreEqual(
                "https://github.com/ginobermudez76/LanScreenShare/releases/tag/v3.4.5",
                fallbackOffer.ApplicationSourceUrl);
        }
    }
}
