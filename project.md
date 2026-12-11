# Pueue_RemoteClient

## Description

Write a remote client for [pueued](https://github.com/Nukesor/pueue). A copy of the pueue repositiory is available in the pueue directory.

This client is similar to the standard pueue client command with some extra argument related to remote connection.

## Options

Extra arguments :


-h --host compute.example.org # the ip or url of the pueued server
--port 7331 # the port to connect to pueued, Default 7331
-k --cert_path /home/user/.config/pueue/certs/cert.pem # the certificate
-s --secret change-me-to-your-daemon-secret # the secret
