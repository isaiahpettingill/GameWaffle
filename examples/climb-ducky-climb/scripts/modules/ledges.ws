# The data columns are altitude, left pixel, width in 8 px tiles, kind, phase,
# and a falling-icicle flag. Kinds: 0 rock, 1 ice, 2 shale, 3 glider, 4 camp.
def pack(left, width, kind, phase, icicle)
  return left + width * 256 + kind * 8192 + phase * 65536 + icicle * 16777216
end

proc load_timed(source: string)
  # Cache the string. WaffleScript routine arguments are evaluated on use.
  local_string.route = source
  local.column = 0
  local.cursor = 1
  local.number = 0
  local.packed = 0
  local.weight = 1
  repeat string.length(local_string.route)
    local.digit = string.index_of("0123456789", string.letter(local_string.route, local.cursor)) - 1
    if local.digit >= 0
      local.number = local.number * 10 + local.digit
    else
      if local.column == 0
        array_append("ledge_height", local.number)
      else
        change local.packed by local.weight * local.number
        if local.column == 1 or local.column >= 4
          change local.weight by 255 * local.weight
        elif local.column == 2
          change local.weight by 31 * local.weight
        else
          change local.weight by 7 * local.weight
        end
      end
      if local.column == 5
        array_append("ledge_detail", local.packed)
        array_append("crumble_until", 0)
        local.packed = 0
        local.weight = 1
        local.column = 0
      else
        change local.column by 1
      end
      local.number = 0
    end
    change local.cursor by 1
  end
  local_string.route = ""
end

def slot(index)
  return index % global.ledge_cycle + global.ledge_offset
end

def altitude(index)
  return array.at("ledge_height", slot(index))
end

def detail(index)
  return array.at("ledge_detail", slot(index))
end

def base_x(row)
  return row % 256
end

def width(row)
  return row / 256 % 32 * 8
end

def kind(row)
  return row / 8192 % 8
end

def phase(row)
  return row / 65536 % 256
end

def slide(t)
  return (63 - math.abs(t / 2 % 64 * 2 - 63)) / 4 - 8
end

def left(row, tick)
  return base_x(row) + math.to_integer(kind(row) == 3) * slide(tick + phase(row))
end

def active_crack(until_tick, tick)
  return math.max(0, until_tick - tick) * math.to_integer(until_tick > global.cracks_since)
end

def remaining(index, tick)
  return active_crack(array.at("crumble_until", slot(index)), tick)
end

proc crack(index)
  if kind(detail(index)) == 2 and remaining(index, global.frame) == 0
    array_set("crumble_until", slot(index), global.frame + 174)
  end
end
