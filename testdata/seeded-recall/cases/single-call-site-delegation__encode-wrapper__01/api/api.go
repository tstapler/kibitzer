package api

import "encoding/json"

func Respond(v any) ([]byte, error) { return encodeBody(v) }

func encodeBody(v any) ([]byte, error) { return json.Marshal(v) }
