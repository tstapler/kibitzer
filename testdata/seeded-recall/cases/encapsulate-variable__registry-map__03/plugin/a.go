package plugin

import "m/registry"

func init() { registry.Handlers["a"] = func() string { return "A" } }
