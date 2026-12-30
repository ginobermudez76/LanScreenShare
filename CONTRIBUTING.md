# Guía de Contribución (`CONTRIBUTING.md`)

Gracias por tu interés en contribuir a **LanScreenShare**.

## 1. Licenciamiento de Contribuciones (`AGPL-3.0-only`)

Todo el código fuente propio de **LanScreenShare** se distribuye exclusivamente bajo la **GNU Affero General Public License v3.0 (`AGPL-3.0-only`)**; consulta el texto completo en [`LICENSE`](LICENSE).

Al enviar un Pull Request o parche a este repositorio, declaras y aceptas que:

1. **Titularidad y derechos suficientes**: eres el autor original de la contribución (o dispones de autorización expresa compatible con `AGPL-3.0-only`) y conservas la titularidad de tus derechos de autor (*no se exige cesión de copyright ni CLA*).
2. **Inbound = Outbound**: autorizas la incorporación, modificación y redistribución de tu aportación bajo **`AGPL-3.0-only`**.
3. **Dependencias y recursos de terceros**:
   - No debes introducir dependencias incompatibles con `AGPL-3.0-only` (por ejemplo, licencias con cláusulas de indemnización comercial adicionales a `AGPL §7(f)` como Adobe DNG SDK, restricciones de uso comercial o licencias propietarias).
   - Si tu cambio añade o actualiza una dependencia permisiva (`MIT`, `BSD-2-Clause`, `BSD-3-Clause`, `Apache-2.0`, `ISC`, `Zlib`, `MPL-2.0`, fuentes `OFL-1.1`), debes actualizar [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) y `licenses/` conservando sus avisos originales sin relicenciarlos como AGPL.

## 2. Estándares de Calidad Obligatorios en PRs

Todo Pull Request hacia `main` debe superar sin excepciones las siguientes compuertas automáticas:

- **CodeScene Code Health `10.00 / 10.00`**: ningún archivo añadido o modificado (C#, Rust o PowerShell) puede bajar de `10.00`. Mantén funciones pequeñas y de responsabilidad única, baja complejidad ciclomática y sin anidamiento profundo (*Bumpy Road*).
- **SonarQube Cloud Quality Gate `OK`**: `0` issues abiertos, `0%` duplicación en código nuevo y **`>= 80%` de cobertura** con pruebas unitarias sobre líneas nuevas de producción.
- **Formato, Linting y Pruebas**:
  - `.NET`:
    ```powershell
    dotnet format --verify-no-changes --verbosity normal
    dotnet build LanScreenShare.sln --configuration Release
    dotnet test LanScreenShare.sln --configuration Release --no-build
    ```
  - `Rust` (cuando se modifiquen crates del workspace):
    ```powershell
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    ```
- **Compuertas *fail-closed* de empaquetado (`win-x64`)**:
  - `scripts/Verify-NoDngSkia.ps1` verifica que `libSkiaSharp.dll` coincida con el build limpio sin Adobe DNG SDK ni Google PIEX fijado en `native/skia-nodng/manifest.json`.
  - `scripts/Verify-ThirdPartyNotices.ps1` verifica la presencia de `LICENSE`, `THIRD-PARTY-NOTICES.md` y `licenses/*`, así como la ausencia de ensamblados exclusivos de `Debug` (`AvaloniaUI.DiagnosticsSupport`).
