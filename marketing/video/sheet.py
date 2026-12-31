import sys, glob
from PIL import Image
files = sorted(glob.glob('build/stills/*.png')) if len(sys.argv) < 2 else [f'build/stills/t{float(a):06.2f}.png' for a in sys.argv[1:]]
cols = 2; w, h = 960, 540
sheet = Image.new('RGB', (cols * w, ((len(files) + 1) // cols) * h))
for i, f in enumerate(files):
    sheet.paste(Image.open(f).convert('RGB').resize((w, h), Image.LANCZOS), ((i % cols) * w, (i // cols) * h))
sheet.save('build/sheet.png')
