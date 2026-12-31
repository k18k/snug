#!/bin/sh
# Creates the test accounts on the development homeserver (docker-compose.yml).
# Safe to run again: an account that exists is left alone.
# These passwords are for the local server only. Never use them anywhere else.
set -eu

SERVER="${SERVER:-http://localhost:8008}"
TOKEN="${TOKEN:-dev-token}"

register() {
    name="$1"
    password="$2"
    # Step 1: the server opens a sign-up session and says what it wants (the token).
    session=$(curl -s -X POST "$SERVER/_matrix/client/v3/register" \
        -H 'Content-Type: application/json' -d '{}' | sed -n 's/.*"session":"\([^"]*\)".*/\1/p')
    # Step 2: the same request again, now with the token and the session.
    answer=$(curl -s -X POST "$SERVER/_matrix/client/v3/register" \
        -H 'Content-Type: application/json' \
        -d "{\"username\":\"$name\",\"password\":\"$password\",\"inhibit_login\":true,\"auth\":{\"type\":\"m.login.registration_token\",\"token\":\"$TOKEN\",\"session\":\"$session\"}}")
    case "$answer" in
        *'"user_id"'*) echo "created  @$name:localhost" ;;
        *M_USER_IN_USE*) echo "exists   @$name:localhost" ;;
        *) echo "FAILED   @$name:localhost  $answer"; exit 1 ;;
    esac
}

# The first account of a new server becomes its administrator.
register admin admin
register ala ala-dev-password
register ola ola-dev-password

# Rooms for the administrator, so that a new server has something to list.
token=$(curl -s -X POST "$SERVER/_matrix/client/v3/login" -H 'Content-Type: application/json' \
    -d '{"type":"m.login.password","identifier":{"type":"m.id.user","user":"admin"},"password":"admin"}' |
    sed -n 's/.*"access_token":"\([^"]*\)".*/\1/p')

room() {
    name="$1"
    alias="$2"
    answer=$(curl -s -X POST "$SERVER/_matrix/client/v3/createRoom" \
        -H 'Content-Type: application/json' -H "Authorization: Bearer $token" \
        -d "{\"name\":\"$name\",\"room_alias_name\":\"$alias\",\"preset\":\"public_chat\"}")
    case "$answer" in
        *'"room_id"'*) echo "created  #$alias:localhost" ;;
        *M_ROOM_IN_USE*) echo "exists   #$alias:localhost" ;;
        *) echo "FAILED   #$alias:localhost  $answer"; exit 1 ;;
    esac
}

room General general
room Rust rust
