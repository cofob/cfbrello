# Starts a machine with the module: the service, its secret, its data, and nginx in front of it.
self:
{
  name = "cfbrello";

  nodes.machine = { pkgs, ... }: {
    imports = [ self.nixosModules.default ];
    services.cfbrello = {
      enable = true;
      domain = "board.test";
      ownerSub = "owner";
      clientSecretFile = pkgs.writeText "secret" "test";
      nginx = true;
      mail = {
        url = "smtps://mail.test";
        from = "cfbrello <board@board.test>";
        user = "board";
        passwordFile = pkgs.writeText "password" "test";
      };
    };
    security.acme = {
      acceptTerms = true;
      defaults.email = "admin@board.test";
    };
    networking.hosts."127.0.0.1" = [ "board.test" ];
  };

  testScript = ''
    machine.wait_for_unit("cfbrello.service")
    machine.wait_for_open_port(8080)
    machine.wait_for_open_port(443)
    assert machine.succeed("curl -fsk https://board.test/healthz") == "ok"
    machine.succeed("curl -fsk https://board.test/ | grep '<div id=\"app\"'")
    assert "https://board.test/mcp" in machine.succeed("curl -fsk https://board.test/.well-known/oauth-protected-resource")
    machine.succeed("test -s /var/lib/cfbrello/cfbrello.db")
    machine.succeed("systemctl restart cfbrello.service")
    machine.wait_for_open_port(8080)
    machine.succeed("systemctl is-active cfbrello.service")
  '';
}
