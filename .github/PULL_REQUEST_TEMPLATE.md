## Resumen

<!-- Describe brevemente qué cambia este PR y por qué. -->

## Issue relacionado

<!-- Ejemplo: Closes #123 o Part of #50 -->

## Tipo de cambio

- [ ] Nueva funcionalidad (`feat`)
- [ ] Corrección de error (`fix`)
- [ ] Refactorización / calidad de código (`refactor`)
- [ ] Documentación / comunidad (`docs` / `chore`)
- [ ] CI / empaquetado / dependencias (`ci` / `build`)

## Checklist de calidad obligatoria

- [ ] **CodeScene Code Health `10.00 / 10.00`** en todos los archivos añadidos o modificados.
- [ ] **SonarQube Cloud Quality Gate `OK`** (`0` issues abiertos, `0%` duplicación en código nuevo).
- [ ] **Licencias (`AGPL-3.0-only`)**: no se añaden dependencias incompatibles; si se añadieron terceros permisivos, se actualizó `THIRD-PARTY-NOTICES.md`.
- [ ] **PR acotado** (`< 100` archivos modificados).

### Verificación local ejecutada

- [ ] Rust: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`
- [ ] Flutter (si aplica): `flutter analyze --fatal-infos`, `flutter test`
- [ ] .NET (si aplica): `dotnet format --verify-no-changes`, `dotnet build`, `dotnet test`
