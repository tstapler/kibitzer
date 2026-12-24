package plugin

import "m/registry"

func init() { registry.Register("a", func() string { return "A" }) }
