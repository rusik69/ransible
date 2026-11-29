getent passwd zed zgrp keyuser | cut -d: -f1,3,7 | sort
getent group zgrp zed | sort
cat /home/keyuser/.ssh/authorized_keys 2>&1; stat -c '%a %U' /home/keyuser/.ssh /home/keyuser/.ssh/authorized_keys 2>&1
crontab -l -u root 2>&1
ls /etc/cron.d 2>&1 | sort; cat /etc/cron.d/ansible_extra 2>&1
