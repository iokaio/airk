# Agent configuration in VS Code

`locations.ts` lists the project-relative files the offline removal check can
read. It follows the native configuration scan order. Management uses the
same paths to identify saved settings reported by the native scan without
loading the Node-only parser in the webview.

`recognizer.ts` recognizes existing AIRK entries and prepares removal of those
entries when the service is unavailable. It does not connect or repair agents.
