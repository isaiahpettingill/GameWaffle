use scenery

# The two invisible painters split the visible terrain between VM events.
# Their placed X coordinates select the lower or upper band.
on start
  set_entity_visible(entity.id, false)
end

on tick
  if scenery.show_terrain()
    local.band = 6 * math.to_integer(entity.x > 0)
    scenery.draw_band(local.band - 5, local.band)
  end
end
