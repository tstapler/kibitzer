package mailtpl

import "strings"

func RenderWelcome(name, tpl string) string { return strings.ReplaceAll(tpl, "{{name}}", name) }
func RenderReset(link, tpl string) string   { return strings.ReplaceAll(tpl, "{{link}}", link) }
