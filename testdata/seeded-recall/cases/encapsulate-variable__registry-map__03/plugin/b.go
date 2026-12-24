package plugin

import "m/registry"

func init() { registry.Handlers["b"] = func() string { return "B" } }
