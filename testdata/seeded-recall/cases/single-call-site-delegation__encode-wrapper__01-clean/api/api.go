package api

import "encoding/json"

func Respond(v any) ([]byte, error) { return json.Marshal(v) }
