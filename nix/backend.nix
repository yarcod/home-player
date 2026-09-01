{
  lib,
  python313Packages,
}:
python313Packages.buildPythonApplication {
  pname = "home-player-backend";
  version = "0.1.0";
  pyproject = true;

  # Only backend/ — the wasm and Tauri trees would invalidate this derivation
  # on every unrelated frontend change.
  src = lib.fileset.toSource {
    root = ../backend;
    fileset = lib.fileset.unions [
      ../backend/home_player
      ../backend/pyproject.toml
      ../backend/tests
    ];
  };

  build-system = [ python313Packages.hatchling ];

  dependencies = [
    python313Packages.fastapi
    python313Packages.httpx
    python313Packages.pydantic
    python313Packages.pyyaml
    python313Packages.websockets
    python313Packages.uvicorn
  ]
  ++ python313Packages.uvicorn.optional-dependencies.standard;

  nativeCheckInputs = [
    python313Packages.pytestCheckHook
    python313Packages.pytest-asyncio
    python313Packages.pytest-httpx
  ];

  pythonImportsCheck = [ "home_player.main" ];

  meta = {
    description = "Home Player backend: aggregates Jellyfin, Sonarr, Radarr, games and desktop apps";
    mainProgram = "home-player-backend";
    platforms = lib.platforms.linux;
  };
}
