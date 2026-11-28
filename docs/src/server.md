# Web UI and API

`ransible serve --listen 127.0.0.1:8080 --data-dir ./data --admin-password-file ./pw` starts the
AWX-style UI and REST API (`/api/v2/…`): projects, inventories, credentials, job templates, jobs with
live output and a per-host drill-down, schedules, notifications, workflows with approvals, surveys,
teams and grants, remote workers, webhooks (GitHub/GitLab) and Prometheus metrics at `/metrics`.
