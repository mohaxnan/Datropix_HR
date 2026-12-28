#!/bin/sh
# Runs once, on the first start of an empty data volume (postgres image entrypoint).
# Creates the roles, gives them the LOCAL password and creates the app database.
set -eu

psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres -f /bootstrap/roles.sql

psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres \
    -v role_password="$APP_ROLE_PASSWORD" -v app_db="$APP_DB_NAME" <<'SQL'
ALTER ROLE app_migrator PASSWORD :'role_password';
ALTER ROLE app_user PASSWORD :'role_password';
ALTER ROLE app_worker PASSWORD :'role_password';
CREATE DATABASE :"app_db" OWNER app_migrator;
SQL
