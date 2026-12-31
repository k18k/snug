#!/bin/sh
# Creates the test accounts on both development homeservers (docker-compose.yml).
# Safe to run again: an account that exists is left alone.
# These passwords are for the local server only. Never use them anywhere else.
set -eu

TOKEN=dev-token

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
        *'"user_id"'*) echo "created  $name on $SERVER" ;;
        *M_USER_IN_USE*) echo "exists   $name on $SERVER" ;;
        *) echo "FAILED   $name on $SERVER  $answer"; exit 1 ;;
    esac
}

# The first account of a new server becomes its administrator.
for SERVER in http://localhost:8009 http://localhost:8008; do
    register admin admin
    register ala ala-dev-password
    register ola ola-dev-password
done

login() {
    curl -s -X POST "$SERVER/_matrix/client/v3/login" -H 'Content-Type: application/json' \
        -d "{\"type\":\"m.login.password\",\"identifier\":{\"type\":\"m.id.user\",\"user\":\"$1\"},\"password\":\"$2\"}" |
        sed -n 's/.*"access_token":"\([^"]*\)".*/\1/p'
}

room() {
    alias="$1"
    settings="$2"
    answer=$(curl -s -X POST "$SERVER/_matrix/client/v3/createRoom" \
        -H 'Content-Type: application/json' -H "Authorization: Bearer $token" \
        -d "{\"room_alias_name\":\"$alias\",$settings}")
    case "$answer" in
        *'"room_id"'*) echo "created  #$alias:localhost" ;;
        *M_ROOM_IN_USE*) echo "exists   #$alias:localhost" ;;
        *) echo "FAILED   #$alias:localhost  $answer"; exit 1 ;;
    esac
}

# Rooms for the administrator, so that a new server has something to list.
token=$(login admin admin)
room general '"name":"General","preset":"public_chat","visibility":"public"'
room rust '"name":"Rust","preset":"public_chat","visibility":"public"'

# An encrypted chat of ala and ola, for calls between two phones.
token=$(login ala ala-dev-password)
room ala-and-ola '"is_direct":true,"preset":"trusted_private_chat","invite":["@ola:localhost"],
    "initial_state":[{"type":"m.room.encryption","content":{"algorithm":"m.megolm.v1.aes-sha2"}}]'
chat=$(curl -s "$SERVER/_matrix/client/v3/directory/room/%23ala-and-ola:localhost" |
    sed -n 's/.*"room_id":"\([^"]*\)".*/\1/p')
direct() {
    curl -s -o /dev/null -X PUT -H 'Content-Type: application/json' -H "Authorization: Bearer $token" \
        "$SERVER/_matrix/client/v3/user/$1/account_data/m.direct" -d "{\"$2\":[\"$chat\"]}"
}
direct @ala:localhost @ola:localhost
token=$(login ola ola-dev-password)
curl -s -o /dev/null -X POST -H "Authorization: Bearer $token" \
    "$SERVER/_matrix/client/v3/join/$chat" -d '{}'
direct @ola:localhost @ala:localhost
