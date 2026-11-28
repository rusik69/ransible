dpkg -l | awk '/kube/ {print $2}' | sort
ls /etc/kubernetes 2>&1 | head
