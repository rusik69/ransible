systemctl is-active probe; systemctl is-enabled probe 2>&1; ls -l /etc/systemd/system/probe.service | awk '{print $1,$3}'; ls /etc/systemd/system/multi-user.target.wants/ | grep probe
