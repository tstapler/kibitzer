package hud

import "m/game"

type HUD struct{ frames int }

func (h *HUD) Tick() { h.frames++ }

func (h *HUD) Color(p *game.Player) string {
	eff := p.HP + p.Shield
	switch {
	case eff*4 < p.MaxHP:
		return "red"
	case eff*2 < p.MaxHP:
		return "yellow"
	}
	return "green"
}
