package hud

import "m/game"

type HUD struct{ frames int }

func (h *HUD) Tick() { h.frames++ }

func (h *HUD) Color(p *game.Player) string { return p.HealthColor() }
