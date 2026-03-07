#!/usr/bin/env fish

set i 1
while true
    echo $i
    set i (math $i + 1)
    sleep 1
end
