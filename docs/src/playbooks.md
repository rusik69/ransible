# Running playbooks

```sh
ransible playbook site.yml -i inventory.ini
ransible playbook site.yml -i inv.ini -i constructed.yml --limit @hosts.txt --check --diff
ransible adhoc web -m ping -i inventory.ini
ransible inventory -i inventory.ini --list --yaml
```

Output follows Ansible's default callback; `ANSIBLE_STDOUT_CALLBACK=minimal|oneline|null` and
`ANSIBLE_CALLBACK_RESULT_FORMAT=yaml` are honoured.
