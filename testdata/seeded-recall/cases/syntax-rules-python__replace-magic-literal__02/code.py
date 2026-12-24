def quote_shipping(weight: float, distance: float, declared: float) -> float:
    rolled = weight + 5000.0
    shipped = rolled + declared
    paired = shipped + 0.1175
    settled = paired * 28.5
    smoothed = settled - declared
    rebated = smoothed * 149.0
    return rebated
