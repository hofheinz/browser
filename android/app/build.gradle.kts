import javax.inject.Inject

plugins {
    id("com.android.application")
}

/** Builds the library in android/jni, which contains core, for the processor types given by the property "abis". */
@CacheableTask
abstract class BuildCore @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:Internal abstract val library: DirectoryProperty
    @get:Internal abstract val repository: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:Input abstract val ndkVersion: Property<String>
    @get:Input abstract val abis: ListProperty<String>
    @get:Input abstract val minSdk: Property<Int>
    @get:Input abstract val rustVersion: Property<String>
    @get:OutputDirectory abstract val output: DirectoryProperty

    @TaskAction fun build() {
        output.get().asFile.deleteRecursively()
        // Paths of the machine it was built on have no place in the app.
        val cargo = System.getenv("CARGO_HOME") ?: (System.getProperty("user.home") + "/.cargo")
        val paths = mapOf(cargo to "cargo", repository.get().asFile.path to "browser")
        val bin = ndk.get().asFile.resolve("toolchains/llvm/prebuilt").listFiles()!!.single().resolve("bin")
        for (abi in abis.get()) {
            val target = TARGETS.getValue(abi)
            val clang = target.replace("armv7-", "armv7a-") + minSdk.get() + "-clang"
            exec.exec {
                workingDir(library)
                commandLine("cargo", "build", "--locked", "--release", "--target", target)
                environment("CARGO_TARGET_${target.uppercase().replace('-', '_')}_LINKER", bin.resolve(clang).path)
                environment("CARGO_TARGET_${target.uppercase().replace('-', '_')}_RUSTFLAGS", paths.map { "--remap-path-prefix=${it.key}=${it.value}" }.joinToString(" "))
            }
            library.get().file("target/$target/release/libbrowser_jni.so").asFile
                .copyTo(output.get().file("$abi/libbrowser_jni.so").asFile)
        }
    }

    private companion object {
        val TARGETS = mapOf(
            "arm64-v8a" to "aarch64-linux-android",
            "armeabi-v7a" to "armv7-linux-androideabi",
            "x86_64" to "x86_64-linux-android",
        )
    }
}

/**
 * Name and number of the version. They come from tags like v0.1.0. What is built from later commits
 * is called 0.1.1-dev.N, after N commits. Android refuses to replace a version by one with a lower
 * number, so between those of releases, there is room for up to 999 such builds.
 */
fun version(): Pair<String, Int> {
    fun git(vararg arguments: String) = providers.exec {
        commandLine("git", *arguments)
        isIgnoreExitValue = true
    }.standardOutput.asText.get().trim()

    fun code(major: Int, minor: Int, patch: Int): Int {
        require(major <= 20 && minor <= 99 && patch <= 999) { "too large for the number of a version" }
        return ((major * 100 + minor) * 1000 + patch) * 1000
    }

    val number = """(\d+)\.(\d+)\.(\d+)"""
    providers.gradleProperty("release").orNull?.let { release ->
        val parts = requireNotNull(Regex(number).matchEntire(release)) { "the version must be like 0.1.0, not $release" }
        val (major, minor, patch) = parts.destructured.toList().map(String::toInt)
        return release to code(major, minor, patch)
    }
    val parts = Regex("v$number-(\\d+)-g.*").matchEntire(git("describe", "--tags", "--long", "--match", "v[0-9]*.[0-9]*.[0-9]*"))
    if (parts == null) {
        val commits = git("rev-list", "--count", "HEAD").toIntOrNull() ?: 0
        return "0.1.0-dev.$commits" to commits + 1
    }
    val (major, minor, patch, commits) = parts.destructured.toList().map(String::toInt)
    if (commits == 0) return "$major.$minor.$patch" to code(major, minor, patch)
    return "$major.$minor.${patch + 1}-dev.$commits" to code(major, minor, patch) + commits.coerceAtMost(999)
}

/** The name that people see, from the file NAME, which the desktop browser uses as well. */
val appName = providers.environmentVariable("BROWSER_NAME").filter { it.isNotEmpty() }
    .orElse(providers.fileContents(rootProject.layout.projectDirectory.file("../NAME")).asText).get().trim()
require(Regex("[A-Za-z][A-Za-z0-9 ]*").matches(appName)) { "the name must consist of letters, digits and spaces: \"$appName\"" }

android {
    // WebView sends the application ID to every site (X-Requested-With), so it must not identify
    // anyone. Android knows the app by it: if it changes, this is another app without the data of the old one.
    namespace = "minimal.browser"
    compileSdk = 37
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "minimal.browser"
        minSdk = 33
        targetSdk = 37
        version().let { (name, code) ->
            versionName = name
            versionCode = code
        }
        resValue("string", "app_name", appName)
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    // No dependency metadata encrypted for Google in the APK.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    buildFeatures.buildConfig = true
    buildFeatures.resValues = true

    testOptions.unitTests.isIncludeAndroidResources = true

    lint {
        warningsAsErrors = false
        abortOnError = true
    }
}

val buildCore = tasks.register<BuildCore>("buildCore") {
    library = rootProject.layout.projectDirectory.dir("jni")
    repository = rootProject.layout.projectDirectory.dir("..")
    for (part in listOf("jni", "../core")) {
        sources.from(rootProject.fileTree(part) { exclude("target", "testdata", "tests", "examples") })
    }
    ndk = androidComponents.sdkComponents.ndkDirectory
    ndkVersion = android.ndkVersion
    minSdk = 33
    abis = providers.gradleProperty("abis").orElse("arm64-v8a,armeabi-v7a,x86_64").map { it.split(',') }
    rustVersion = providers.exec {
        workingDir(rootProject.file("jni"))
        commandLine("rustc", "--version")
    }.standardOutput.asText
}

androidComponents.onVariants { variant ->
    variant.sources.jniLibs?.addGeneratedSourceDirectory(buildCore, BuildCore::output)
}

// Unit tests use the core as well, built for the machine they run on.
val buildHostCore = tasks.register<Exec>("buildHostCore") {
    workingDir(rootProject.file("jni"))
    commandLine("cargo", "build", "--locked", "--release")
}

tasks.withType<Test>().configureEach {
    dependsOn(buildHostCore)
    // Robolectric loads classes several times, but Java loads a library only once.
    setForkEvery(1)
    systemProperty("java.library.path", rootProject.file("jni/target/release").path)
    systemProperty("screens", layout.buildDirectory.dir("screens").get().asFile.path)
    // Addresses of servers for tests of synchronisation, see SyncTest.
    for (name in listOf("webdav", "caldav")) systemProperty(name, providers.gradleProperty(name).getOrElse(""))
    // Robolectric reaches into the JDK.
    jvmArgs("--add-opens=java.base/java.lang=ALL-UNNAMED", "--add-opens=java.base/java.util=ALL-UNNAMED", "--add-opens=java.base/java.io=ALL-UNNAMED")
}

dependencies {
    implementation("androidx.webkit:webkit:1.18.0")
    // Android's own client does not know the methods of WebDAV.
    implementation("com.squareup.okhttp3:okhttp:5.5.1")
    testImplementation("junit:junit:4.13.2")
    // Shows screens without a device.
    testImplementation("org.robolectric:robolectric:4.18.1")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
}
