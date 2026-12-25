"""JPEG-LS encoder (ITU-T T.87) of line-interleaved colour.

imagecodecs has no option for it. The streams are only used once CharLS has
decoded them to the samples that this encoder says it wrote.
"""
import struct

J = [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 9, 10, 11, 12,
     13, 14, 15]
RESET = 64


class Bits:
    def __init__(self):
        self.out, self.byte, self.free = bytearray(), 0, 8

    def put(self, value, count):
        for shift in range(count - 1, -1, -1):
            self.free -= 1
            self.byte |= (value >> shift & 1) << self.free
            if self.free == 0:
                self.out.append(self.byte)
                self.free = 7 if self.byte == 0xFF else 8
                self.byte = 0

    def finish(self):
        if self.free < 8 and not (self.free == 7 and self.out[-1:] == b"\xff"):
            self.out.append(self.byte)
        elif self.free == 7:
            self.out.append(0)
        return bytes(self.out)


class Coder:
    """8-bit samples, default parameters."""

    def __init__(self, near):
        self.near, self.step = near, 2 * near + 1
        self.range = (255 + 2 * near) // self.step + 1
        self.qbpp = (self.range - 1).bit_length()
        self.limit = 32
        clip = lambda value, low: low if value > 255 or value < low else value
        self.t1 = clip(3 + 3 * near, near + 1)
        self.t2 = clip(7 + 5 * near, self.t1)
        self.t3 = clip(21 + 7 * near, self.t2)
        self.a = [max(2, (self.range + 32) >> 6)] * 367
        self.b, self.c, self.n = [0] * 367, [0] * 367, [1] * 367
        self.negative = [0] * 367
        self.bits = Bits()

    def quantize(self, d):
        size = abs(d)
        level = (0 if size <= self.near else 1 if size < self.t1 else 2 if size < self.t2
                 else 3 if size < self.t3 else 4)
        return -level if d < 0 else level

    def error(self, value, guess, sign):
        """Error to be coded and the sample that the decoder will have."""
        error = sign * (value - guess)
        if error > 0:
            error = (error + self.near) // self.step
        else:
            error = -((self.near - error) // self.step)
        seen = min(max(guess + sign * error * self.step, 0), 255)
        if error < 0:
            error += self.range
        if error >= (self.range + 1) // 2:
            error -= self.range
        return error, seen

    def golomb(self, value, k, limit):
        high = value >> k
        if high < limit - self.qbpp - 1:
            self.bits.put(1, high + 1)
            self.bits.put(value & ((1 << k) - 1), k)
        else:
            self.bits.put(1, limit - self.qbpp)
            self.bits.put(value - 1, self.qbpp)

    def k(self, q, total):
        k = 0
        while self.n[q] << k < total:
            k += 1
        return k

    def regular(self, value, ra, rb, rc, context):
        sign = -1 if context < 0 else 1
        q = abs(context)
        guess = min(ra, rb) if rc >= max(ra, rb) else max(ra, rb) if rc <= min(ra, rb) \
            else ra + rb - rc
        guess = min(max(guess + sign * self.c[q], 0), 255)
        error, seen = self.error(value, guess, sign)
        k = self.k(q, self.a[q])
        if self.near == 0 and k == 0 and 2 * self.b[q] <= -self.n[q]:
            mapped = 2 * error + 1 if error >= 0 else -2 * (error + 1)
        else:
            mapped = 2 * error if error >= 0 else -2 * error - 1
        self.golomb(mapped, k, self.limit)
        self.b[q] += error * self.step
        self.a[q] += abs(error)
        if self.n[q] == RESET:
            self.a[q] >>= 1
            self.b[q] >>= 1
            self.n[q] >>= 1
        self.n[q] += 1
        if self.b[q] <= -self.n[q]:
            self.b[q] = max(self.b[q] + self.n[q], 1 - self.n[q])
            self.c[q] = max(self.c[q] - 1, -128)
        elif self.b[q] > 0:
            self.b[q] = min(self.b[q] - self.n[q], 0)
            self.c[q] = min(self.c[q] + 1, 127)
        return seen

    def interruption(self, value, ra, rb, run_index):
        kind = int(abs(ra - rb) <= self.near)
        q = 365 + kind
        sign = -1 if kind == 0 and ra > rb else 1
        error, seen = self.error(value, ra if kind else rb, sign)
        k = self.k(q, self.a[q] + (self.n[q] >> 1 if kind else 0))
        many = 2 * self.negative[q] >= self.n[q]
        extra = int(error > 0 and k == 0 and not many or error < 0 and (many or k != 0))
        mapped = 2 * abs(error) - kind - extra
        self.golomb(mapped, k, self.limit - J[run_index] - 1)
        self.negative[q] += error < 0
        self.a[q] += (mapped + 1 - kind) >> 1
        if self.n[q] == RESET:
            self.a[q] >>= 1
            self.negative[q] >>= 1
            self.n[q] >>= 1
        self.n[q] += 1
        return seen

    def line(self, values, above, corner, run_index):
        width, seen, x = len(values), [], 0
        while x < width:
            ra = seen[x - 1] if x else above[0]
            rb = above[x]
            rc = above[x - 1] if x else corner
            rd = above[min(x + 1, width - 1)]
            context = (81 * self.quantize(rd - rb) + 9 * self.quantize(rb - rc)
                       + self.quantize(rc - ra))
            if context:
                seen.append(self.regular(values[x], ra, rb, rc, context))
                x += 1
                continue
            start = x
            while x < width and abs(values[x] - ra) <= self.near:
                seen.append(ra)
                x += 1
            run = x - start
            while run >= 1 << J[run_index]:
                self.bits.put(1, 1)
                run -= 1 << J[run_index]
                run_index = min(run_index + 1, 31)
            if x == width:
                if run:
                    self.bits.put(1, 1)
                break
            self.bits.put(0, 1)
            self.bits.put(run, J[run_index])
            seen.append(self.interruption(values[x], ra, above[x], run_index))
            run_index = max(run_index - 1, 0)
            x += 1
        return seen, run_index


def encode_lines(image, near=0):
    """(stream, decoded samples) of rows x cols x 3 bytes, one scan, ILV=1."""
    rows, cols, count = len(image), len(image[0]), len(image[0][0])
    coder = Coder(near)
    above = [[0] * cols for _ in range(count)]
    corner, runs, decoded = [0] * count, [0] * count, []
    for row in image:
        lines = []
        for part in range(count):
            line, runs[part] = coder.line([int(pixel[part]) for pixel in row], above[part],
                                          corner[part], runs[part])
            corner[part], above[part] = above[part][0], line
            lines.append(line)
        decoded.append(list(zip(*lines)))
    frame = struct.pack(">BHHB", 8, rows, cols, count)
    scan = bytes([count])
    for part in range(count):
        frame += bytes([part + 1, 0x11, 0])
        scan += bytes([part + 1, 0])
    scan += bytes([near, 1, 0])
    stream = b"\xff\xd8"
    for marker, payload in ((0xF7, frame), (0xDA, scan)):
        stream += struct.pack(">BBH", 0xFF, marker, len(payload) + 2) + payload
    return stream + coder.bits.finish() + b"\xff\xd9", decoded
